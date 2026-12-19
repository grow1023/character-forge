// Stdio smoke test of the ultron-core release binary. Node standard library only.
// ULTRON_HOME is used only when it is an existing folder below ~/.ultron-d/.tmp; any other
// value stops the script with an error before it writes anything (review MINOR 2). With no
// ULTRON_HOME it makes a new folder below ~/.ultron-d/.tmp. The script (not the core) adds the
// samples folder to roots.txt of that home.
// Prints one JSON line. Exit 0 only when every check passes and idle_rss_kb < 51200.
import { spawn, execFileSync } from 'node:child_process';
import { appendFileSync, mkdirSync, realpathSync, writeFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const TMP = path.join(process.env.HOME, '.ultron-d/.tmp');
const BIN = process.argv[2] || path.join(process.env.HOME, '.ultron-d/.target/release/ultron-core');
const WAIT_MS = 10000;
const stamp = Date.now() + '-' + process.pid;

function refuse(why) {
  console.log(JSON.stringify({ error: why }));
  process.exit(2);
}

function pickHome() {
  const given = process.env.ULTRON_HOME;
  if (given) {
    let real;
    let tmpReal;
    try { real = realpathSync(given); tmpReal = realpathSync(TMP); } catch { refuse('ULTRON_HOME does not exist; nothing written'); }
    if (!real.startsWith(tmpReal + path.sep) || !statSync(real).isDirectory()) {
      refuse('ULTRON_HOME is not a folder below ~/.ultron-d/.tmp; nothing written');
    }
    return real;
  }
  const dir = path.join(TMP, 'smoke-home-' + stamp);
  mkdirSync(dir); // one level: a missing ~/.ultron-d/.tmp fails here
  return dir;
}

const home = pickHome();
const samples = path.join(TMP, 'smoke-samples-' + stamp);
mkdirSync(samples);
const defectPath = path.join(samples, 'loader.rs');
const fixedPath = path.join(samples, 'loader-fixed.rs');
writeFileSync(defectPath, '// ULTRON_FIXTURE_DEFECT\nfn load_all() -> Vec<Row> { db.all() }\n');
writeFileSync(fixedPath, '// ULTRON_FIXTURE_FIXED\nfn load_page(limit: usize) -> Vec<Row> { db.page(limit) }\n');
appendFileSync(path.join(home, 'roots.txt'), '# smoke samples ' + stamp + '\n' + realpathSync(samples) + '\n');

const env = {
  PATH: process.env.PATH, HOME: process.env.HOME, ULTRON_HOME: home,
  ULTRON_CRITIC_CMD: process.execPath + ' ' + path.join(HERE, 'tests/fixtures/fake-critic.mjs'),
  ULTRON_CRITIC_TIMEOUT_MS: '8000',
  // Phase 2: the router of the test fixture and the family of the critic.
  ULTRON_CRITICS_DIR: path.join(HERE, 'tests/fixtures/critics'),
  ULTRON_CRITIC_FAMILY: 'gemini',
};
const child = spawn(BIN, [], { stdio: ['pipe', 'pipe', 'ignore'], env });
let buf = '';
let badLines = 0;
const waiters = new Map();
child.stdout.on('data', (d) => {
  buf += d;
  let i;
  while ((i = buf.indexOf('\n')) >= 0) {
    const line = buf.slice(0, i).trim();
    buf = buf.slice(i + 1);
    if (!line) continue;
    let m;
    try { m = JSON.parse(line); } catch { badLines += 1; continue; }
    if (m.id !== undefined && waiters.has(m.id)) { waiters.get(m.id)(m); waiters.delete(m.id); }
  }
});
const exited = new Promise((res) => child.on('exit', (code) => res(code)));
const send = (o) => child.stdin.write(JSON.stringify(o) + '\n');
let nextId = 1;
const req = (method, params) => new Promise((res, rej) => {
  const id = nextId++;
  const t = setTimeout(() => rej(new Error('timeout ' + method)), WAIT_MS);
  waiters.set(id, (m) => { clearTimeout(t); res(m); });
  send({ jsonrpc: '2.0', id, method, params });
});
const call = async (name, args) => {
  const r = await req('tools/call', { name, arguments: args });
  const text = r.result?.content?.[0]?.text;
  return { isError: !!r.result?.isError, body: text ? JSON.parse(text) : null };
};
const withLimit = (p, ms, what) => Promise.race([p, new Promise((_, rej) => setTimeout(() => rej(new Error('timeout ' + what)), ms))]);

const project = 'smoke-' + stamp.replace(/[^0-9a-z-]/g, '').slice(0, 40);
const checks = {};
const out = { checks, tools: [], idle_rss_kb: null, exit_code: null, exit_ms: null, project_id: project, home_is_temp: realpathSync(home).startsWith(realpathSync(TMP) + path.sep) };

async function run() {
  const init = await req('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'smoke', version: '0' } });
  checks.initialize = !!init.result?.protocolVersion;
  send({ jsonrpc: '2.0', method: 'notifications/initialized' });
  const list = await req('tools/list', {});
  out.tools = (list.result?.tools ?? []).map((t) => t.name).sort();
  checks.tools_exact = JSON.stringify(out.tools) === JSON.stringify(['ultron_critique', 'ultron_promote', 'ultron_status']);
  const st = await call('ultron_status', {});
  checks.status = !st.isError && typeof st.body?.rss_kb === 'number' && typeof st.body?.store_path === 'string' && !!st.body?.version;
  // Added in Phase 2 (contract section 7); the 9 Phase 1 checks stay.
  checks.status_phase2 = ['router', 'critics', 'config', 'projects', 'low_delta_rule', 'export_check_failed'].every((k) => k in (st.body ?? {}))
    && st.body?.config === 'ok';
  const base = { project_id: project, prd_intent: 'Load rows without unbounded memory.', worker_agent: 'smoke' };
  const first = await call('ultron_critique', { ...base, artifact_path: defectPath });
  const crit = (first.body?.findings ?? []).filter((f) => f.severity === 'CRITICAL');
  checks.defect_await_refine = !first.isError && first.body?.state === 'AwaitRefine' && crit.length === 1;
  checks.router_file = first.body?.router === 'file' && (first.body?.techniques?.length ?? 0) >= 2
    && first.body?.techniques?.includes(crit[0]?.technique);
  const resolutions = crit.map((f) => ({ finding_id: f.id, decision: 'accepted', reason: 'Paged reads replace the full load.' }));
  const second = await call('ultron_critique', { ...base, artifact_path: fixedPath, episode_id: first.body?.episode_id, resolutions });
  checks.fixed_passed = !second.isError && second.body?.state === 'Passed' && second.body?.delta === 33 && typeof second.body?.export_path === 'string';
  // Phase 3: the key of a candidate is the category (contract section 5).
  const promo = await call('ultron_promote', { dry_run: true, project_id: project });
  const row = (promo.body?.candidates ?? []).find((c) => c.category === '1006');
  checks.promote_dry_run = !promo.isError && promo.body?.dry_run === true && (row?.accepted_projects ?? 0) >= 1;
  // Phase 3: dry_run false writes the global export (contract section 7).
  const real = await call('ultron_promote', { dry_run: false });
  checks.global_export = !real.isError && typeof real.body?.global_export?.path === 'string';
  await new Promise((r) => setTimeout(r, 5000));
  out.idle_rss_kb = parseInt(execFileSync('ps', ['-o', 'rss=', '-p', String(child.pid)]).toString().trim(), 10);
  checks.idle_rss_below_51200 = out.idle_rss_kb < 51200;
  const t0 = Date.now();
  child.stdin.end();
  out.exit_code = await withLimit(exited, 5000, 'exit after stdin close');
  out.exit_ms = Date.now() - t0;
  checks.exit_on_stdin_close = out.exit_code === 0;
  checks.stdout_protocol_only = badLines === 0;
}

let ok = false;
try {
  await run();
  const expected = ['initialize', 'tools_exact', 'status', 'defect_await_refine', 'fixed_passed',
    'promote_dry_run', 'idle_rss_below_51200', 'exit_on_stdin_close', 'stdout_protocol_only', 'status_phase2', 'router_file',
    'global_export'];
  ok = expected.every((k) => checks[k] === true);
} catch (e) {
  out.error = String(e.message || e);
}
console.log(JSON.stringify(out));
if (child.exitCode === null) child.kill();
process.exit(ok ? 0 : 1);
