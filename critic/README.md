# ULTRON 비평 서버

작업한 AI가 아닌 다른 계열의 모델이 결과를 채점하게 하는 MCP 서버입니다. 작업 에이전트(예: Codex)가 `ultron_critique` 도구를 부르면, 서버는 다른 계열의 비평 모델(예: Claude)을 도구 없이 빈 폴더에서 실행합니다. 비평 기법 12개(반대 검토, 사전 부검, 레드팀 등) 가운데 산출물 종류에 맞는 2~4개를 고릅니다.

```mermaid
sequenceDiagram
    participant W as 작업 에이전트
    participant U as 비평 서버
    participant C as 다른 계열 비평 모델
    W->>U: ultron_critique(산출물, 의도)
    U->>C: 기법 지시문 + 산출물 (도구 없음)
    C-->>U: 점수, 결함 목록
    U-->>W: 합격 또는 고칠 점
    Note over U: 3회 안에 못 넘으면 사람에게 넘김
```

## 합격 조건

1. 치명적(CRITICAL) 결함이 0건입니다.
2. 점수가 88점 이상입니다. 이 값은 `critics.toml`에서 바꿀 수 있습니다. 88점이 적절한지는 아직 검증하지 않았습니다.
3. 프로젝트에 검증 명령을 등록했다면 그 명령의 종료 코드가 0입니다.

세 번 고쳐도 못 넘으면 `Escalated` 상태로 끝나고 사람이 판단합니다. 기록은 SQLite(`ULTRON_HOME/store/ultron.sqlite`)에 쌓이고 지우지 않습니다.

## 설치

필요한 것: Rust 1.97, Node.js(테스트용), Python 3, 비평 모델로 쓸 CLI(기본 어댑터는 Claude Code CLI).

```bash
# 경로에 콜론(:)이 있으면 cargo가 실패합니다. 그런 경로라면 콜론 없는 링크를 만들어 쓰십시오.
cd critic/ultron-core
cargo build --release
mkdir -p ~/.ultron-d/.tmp            # 테스트가 이 폴더 아래에서만 파일을 만듭니다
cargo test --release                 # 160개 시험, 실제 모델은 부르지 않습니다

mkdir -p ~/ultron-home && cp ../home-template/critics.toml ~/ultron-home/
# critics.toml의 /ABSOLUTE/PATH/TO 를 이 저장소의 실제 경로로 바꿉니다.
```

## 에이전트에 연결

Claude Code가 작업자이고 다른 모델이 비평한다면 비평 어댑터를 그 모델의 CLI로 바꿔야 합니다. 기본 어댑터는 Claude CLI용 하나뿐입니다. Codex 같은 다른 에이전트가 작업자일 때 그대로 쓸 수 있습니다.

```bash
# Codex 예시 (~/.codex/config.toml)
[mcp_servers.ultron]
command = "/ABSOLUTE/PATH/TO/target/release/ultron-core"
env = { ULTRON_HOME = "/ABSOLUTE/PATH/TO/ultron-home", ULTRON_CRITICS_DIR = "/ABSOLUTE/PATH/TO/character-forge/critic/ultron-critics" }
```

## 알려진 한계

- 비평 어댑터는 Claude Code CLI용 하나만 들어 있습니다. 다른 CLI는 `ultron-critics/bin/critic-claude.sh`를 본떠 만들어야 합니다.
- 내보내기 형식(JSON-LD)에는 원작자의 지식 관리 도구용 필드(`gemma_os_promotion`)가 남아 있습니다. 쓰지 않으면 무시해도 됩니다.
- 비평 모델의 판단도 틀릴 수 있습니다. 사람 검수판의 결정이 최종입니다.
