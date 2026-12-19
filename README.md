# character-forge

**내 캐릭터 시트 이미지를 넣으면, AI 에이전트가 움직이고 말하는 3D 모델로 만들어 줍니다.** 단계마다 자동 검사, 다른 계열 AI의 비평, 사람의 승인을 거칩니다. 사람이 승인해야 다음 단계로 넘어갑니다.

| 넣는 것: 캐릭터 시트 | 나오는 것: 3D 모델 | 움직임과 말하기 |
|---|---|---|
| <img src="examples/voidy/media/concept-sprite.webp" width="220" alt="입력한 2D 캐릭터 그림"> | <img src="examples/voidy/media/fur-render.jpg" width="220" alt="만들어진 3D 털 인형 렌더"> | [동작 영상](examples/voidy/media/acting.mp4) · [말하기 영상](examples/voidy/media/speech.mp4) |

위 결과는 이 절차로 만든 예시(VOIDLIGHT의 캐릭터 보이디)입니다. **이 저장소는 보이디 3D 모델을 나눠 주지 않습니다.** 모델 파일은 들어 있지 않고, 예시 그림과 영상은 결과를 보여 주는 용도로만 넣었습니다. 여러분의 캐릭터 시트를 넣으면 여러분의 캐릭터가 나옵니다.

[English summary](#english)

```mermaid
flowchart LR
    A[원화] --> B[4방향 그림]
    B --> C[3D 메시]
    C --> D[파츠·UV 정리]
    D --> E[리그·표정]
    E --> F[동작]
    F --> G[말하기]
    G --> H[완성]
    C -.-> R{사람 검수판}
    R -->|승인| D
    R -->|반려+메모| C
```

## 무엇이 들어 있나

| 폴더 | 내용 |
|---|---|
| [`SKILL.md`](SKILL.md) | 에이전트(Claude Code, Codex)가 읽고 따라 하는 단계별 절차입니다. 도구는 정해 두지 않았습니다. Tripo3D든 Blender 수작업이든 가진 것을 씁니다. |
| [`checks/`](checks) | 3D 파일 검사(`glb_inspect.py`)와 같은 카메라로 중립·극단 자세를 렌더하는 비교 도구(`pose_sweep.py`)입니다. |
| [`review/`](review) | 사람 검수판을 만드는 도구입니다. 단계마다 승인·반려·보류와 메모를 남기고 `decisions.json`으로 내보냅니다. |
| [`critic/`](critic) | 작업한 AI와 다른 계열의 모델이 결과를 채점하는 MCP 서버(ULTRON)입니다. |
| [`docs/TOOLS.md`](docs/TOOLS.md) | 실제 제작에서 도구마다 무엇을 했는지 적었습니다. Blender, Tripo3D, SAM 2.1, MuJoCo, 계획만 하고 하지 않은 Unreal Engine까지 포함합니다. |
| [`docs/LESSONS.md`](docs/LESSONS.md) | 실패할 때마다 만든 검사 18가지입니다. |
| [`examples/voidy/`](examples/voidy) | 결과 예시입니다. 보이디의 렌더 사진과 영상, 검수판 견본만 있고 3D 모델 파일은 없습니다. |

## 어떻게 만들어졌나

처음부터 쉬운 캐릭터로 시작하지 않았습니다. 금속판이 미끄러지며 말하는 로봇 얼굴(영화 속 울트론 스타일)이라는 어려운 목표를 먼저 잡았습니다. 2D 애니메이션은 고개를 돌릴 수 없었고, 얼굴 애니메이션 모델은 금속 얼굴을 얼굴로 인식하지 못했고, 영상 생성 모델은 실시간 회전이 안 됐습니다. 3D로 넘어간 뒤에는 쉬는 자세에서는 멀쩡하던 모델이 움직이면 깨졌습니다. 그 실패마다 검사를 하나씩 만들었습니다.

그다음 캐릭터인 보이디는 같은 절차를 바꾸지 않고 적용했습니다. 보이디도 두 번 실패했지만(팔이 서로 뚫고 지나감, 눈꺼풀이 눈을 파고듦) 울트론 때 만든 검사가 둘 다 잡았습니다.

울트론은 마블의 캐릭터라서 이 저장소에는 울트론 모델, 렌더, 원화를 넣지 않았습니다.

## 시작하기

필요한 것: Python 3.10 이상, Blender 4.2 이상(`blender` 명령), ffmpeg. 비평 서버를 쓰려면 Rust 1.97과 Node.js가 더 필요합니다.

```bash
git clone https://github.com/grow1023/character-forge.git
cd character-forge

# 1. 검사 도구가 이 컴퓨터에서 동작하는지 확인합니다 (Blender로 작은 시험 모델을 만들어 검사)
bash checks/tests/test_checks.sh

# 2. 검수판이 어떻게 생겼는지 견본으로 봅니다 (보이디 예시)
python3 review/make_board.py examples/voidy/stages.json
open examples/voidy/board.html        # Windows: start, Linux: xdg-open
```

그다음 내 캐릭터 시트를 준비합니다. 정면 그림 한 장이면 시작할 수 있고, 정면·옆면·뒷면을 한 장에 그린 시트가 있으면 4방향 그림 단계를 건너뜁니다. 직접 그렸거나 쓸 권리가 있는 그림이어야 합니다. 에이전트에게는 이렇게 말하면 됩니다.

> character-forge의 SKILL.md를 읽고, 내 캐릭터 시트(`my-character-sheet.png`)로 1단계부터 시작해 줘. 단계가 끝날 때마다 검수판을 만들고 멈춰.

에이전트가 검수판(`RUN/board.html`)을 만들고 멈추면, 열어서 단계마다 결정하고 “결정 내보내기”를 누릅니다. 받은 `decisions.json`을 같은 폴더에 두고 “이어서 해 줘”라고 하면 승인한 단계는 다음으로 넘어가고, 반려한 단계는 메모대로 다시 합니다.

## 비용과 승인

Tripo3D, 이미지 생성, 음성 생성은 유료 서비스입니다. `SKILL.md`는 에이전트가 유료 호출 전에 서비스, 호출 횟수, 비용을 먼저 묻도록 정해 두었습니다. API 키는 환경 변수로만 읽고 파일에 쓰지 않습니다.

## 검증한 것과 하지 않은 것

검증한 것: 검사 도구의 자체 시험(정상 모델 통과, 깨진 파일과 면 수 초과 거부, 극단 자세 검출), 비평 서버 시험 160개, 검수판의 저장·복원·반려 메모 강제입니다. `gates/verify_character_forge.sh`가 이 시험들과 비밀값·개인 경로 검사를 한 번에 돌립니다.

검증하지 않은 것: 다른 사람의 캐릭터로 처음부터 끝까지 돌린 적은 아직 없습니다. 원작자의 두 캐릭터(울트론, 보이디)에서 나온 절차입니다. Windows와 Linux에서는 실행해 보지 않았습니다.

## License

코드는 MIT 라이선스입니다. 보이디는 VOIDLIGHT의 브랜드 캐릭터이며 MIT 라이선스에 포함되지 않습니다. `examples/voidy/`의 그림과 영상은 결과를 보여 주는 용도로만 넣었으며, 입력 그림이나 다른 작업의 소재로 쓸 수 없습니다([examples/voidy/LICENSE.md](examples/voidy/LICENSE.md)).

---

## English

**Give it your character sheet image; an AI agent turns it into a rigged, speaking 3D model.** The Voidy pictures above are an example result only. This repository does not distribute the Voidy 3D model, and the example media may not be used as input or reused.

character-forge is a workflow for building a rigged, speaking 3D character from one image with an AI agent (Claude Code, Codex, or similar). Each stage ends with automatic checks, a critique by a model from a different family, and a human decision on a local review board. The agent stops after every stage and continues only from the human's `decisions.json`.

- `SKILL.md`: the stage-by-stage procedure the agent follows. Any generator works (Tripo3D, other image-to-3D services, or Blender by hand).
- `checks/`: `glb_inspect.py` (GLB structure, rig, face shapes) and `pose_sweep.py` (renders neutral and extreme poses with one fixed camera, because most failures appear only in motion).
- `review/`: builds the human review board (approve / reject / hold with notes, exported as `decisions.json`).
- `critic/`: ULTRON, a Rust MCP server that sends work to a critic of a different model family, with 12 critique techniques and a pass line (no critical finding, score 88 or more, project check exit 0, at most 3 loops before a human decides).
- `docs/TOOLS.md` (Korean): what each tool actually did in production, including the plans that were never executed (Unreal Engine 5, manual retopology).

The workflow came from building a hard character first (a sliding-plate robot face) and then applying the same stages to a second character (Voidy, a fur doll). Ultron is Marvel IP, so no Ultron assets are included. Not yet tested: a third-party character end to end, Windows, Linux.
