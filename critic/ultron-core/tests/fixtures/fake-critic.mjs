// Fake critic for ULTRON tests (ultron-critics/contract/critic-contract.md, "Fake critic").
// Deterministic: the reply depends only on marker strings inside the ARTIFACT part of the
// request. It never starts a model and never uses the network.
import { spawn } from 'node:child_process';
import { writeFileSync } from 'node:fs';

let input = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', (chunk) => { input += chunk; });
process.stdin.on('end', () => main(input));

function artifactPart(req) {
  const start = req.indexOf('\n## ARTIFACT\n');
  if (start < 0) return '';
  const end = req.lastIndexOf('\n## OUTPUT\n');
  return req.slice(start, end > start ? end : undefined);
}

function firstTechnique(req) {
  const m = req.match(/^### ([A-Za-z]+)$/m);
  return m ? m[1] : 'DevilsAdvocate';
}

function reply(score, findings) {
  const parts = { prd_alignment: score, robustness: score, completeness: score };
  process.stdout.write(JSON.stringify({ score, score_parts: parts, findings }));
}

// Phase 3 contract section 8: with the part CATEGORIES each finding of the markers above
// carries the category 1006.
let withCategories = false;

function finding(technique, proposal) {
  const base = {
    severity: 'CRITICAL',
    technique,
    flaw_pattern: 'UnboundedInMemoryLoad',
    critique: 'The function loads every row into memory, so a large store exhausts memory.',
    proposal,
    target: 'load_all',
  };
  return withCategories ? { ...base, category: '1006' } : base;
}

function categoryFinding(technique, category) {
  const f = {
    severity: 'MAJOR',
    technique,
    flaw_pattern: 'CategoryFixtureFlaw',
    critique: 'The fixture names a defect of one category.',
    proposal: 'Correct the defect that the fixture names.',
  };
  if (category !== undefined) f.category = category;
  return f;
}

function main(req) {
  const art = artifactPart(req);
  const tech = firstTechnique(req);
  withCategories = req.includes('\n## CATEGORIES\n');
  // Phase 3 fix round 1: ULTRON_FIXTURE_CATRAW[<text>] gives one MAJOR finding whose category
  // value is <text> as it stands (for example a whole line "<id>: <name>" of CATEGORIES).
  const raw = art.match(/ULTRON_FIXTURE_CATRAW\[([^\]\n]*)\]/);
  if (raw) return reply(70, [categoryFinding(tech, raw[1])]);
  const cat = art.match(/ULTRON_FIXTURE_CAT_([0-9]+|other)\b/);
  if (cat) return reply(70, [categoryFinding(tech, cat[1])]);
  if (art.includes('ULTRON_FIXTURE_NOCAT')) return reply(70, [categoryFinding(tech, undefined)]);
  if (art.includes('ULTRON_FIXTURE_BADCAT')) return reply(70, [categoryFinding(tech, '9999')]);
  if (art.includes('ULTRON_FIXTURE_DEFECT')) return reply(60, [finding(tech, 'Read rows in pages of at most 500 with a LIMIT clause.')]);
  if (art.includes('ULTRON_FIXTURE_FIXED')) return reply(93, []);
  if (art.includes('ULTRON_FIXTURE_MALFORMED')) return process.stdout.write('this is not JSON');
  if (art.includes('ULTRON_FIXTURE_SLOWCHILD')) return slowChild();
  if (art.includes('ULTRON_FIXTURE_SLOW')) return setTimeout(() => reply(90, []), 60000);
  if (art.includes('ULTRON_FIXTURE_NOPROPOSAL')) return reply(70, [finding(tech, '')]);
  return reply(90, []);
}

// A child that sleeps longer than any test limit and keeps standard output open. Its process
// id goes to slowchild.pid in the working folder. Then this process sleeps too.
function slowChild() {
  const child = spawn(process.execPath, ['-e', 'setTimeout(() => {}, 120000)'], { stdio: ['ignore', 'inherit', 'ignore'] });
  writeFileSync('slowchild.pid', String(child.pid));
  setTimeout(() => reply(90, []), 60000);
}
