# 생존 세션의 화면·목록 응급 복구 참고 코드

2026-11-07 `SKU추천엔진` Codex 세션에 실제 사용한 임시 파일의 사본이다.
조사 근거, 실패한 시도, 복구 절차, 검증과 제품화 요구사항은
[살아 있는 세션 복구 조사](../../docs/live-session-recovery.md)에 기록했다.

제품 기본 실행 경로가 아니며 자동 로드하지 않는다. `.example` 확장자는 실행·로드용
스크립트가 아니라 당시 스냅샷임을 나타낸다. 사용자 경로와 대상 소켓이 고정돼 있어
다른 세션에 그대로 실행하면 안 된다. 당시 `/private/tmp` 원본이 정리되더라도
복구 방법을 검토할 수 있게 보존한다. CLI 대화 본문과 원시 화면은 포함하지 않는다.

| 스냅샷 | 역할 |
|---|---|
| [eam-recover-display.py.example](snapshots/eam-recover-display.py.example) | 기존 화면 소켓에 접속하는 Python TTY 클라이언트 |
| [eam-recover-emacs.el.example](snapshots/eam-recover-emacs.el.example) | 해당 클라이언트를 현재 EAM/Ghostel 버퍼에서 실행 |
| [eam-recover-session-list.el.example](snapshots/eam-recover-session-list.el.example) | 살아 있는 복구 버퍼를 현재 Emacs 목록에 병합하는 임시 advice |

owner·lock 파일을 재생성하거나 기존 Codex를 종료/재시작하지 않았다. 인증·lease·quick
수명·handshake 기한·backpressure·정상 attach 부가 기능은 제품 수준으로 구현하지
않았다. 정식 기능에서는 이 코드를 그대로 기본 경로에 추가하지 말고 문서의 요구사항에
따라 native 복구 경로와 증거를 구분하는 상태 모델로 통합한다.
