# 살아 있는 세션의 화면·목록 복구 조사와 기능 설계

2026-11-07 macOS의 실제 Codex 세션에서 조사·복구했다. 이 문서는 재사용 가능한
진단 절차, 당시의 증거, 임시 복구 방법과 정식 기능의 요구사항을 함께 보관한다.
**현재 정식 복구 기능이 구현됐다는 뜻은 아니다.** 기존 Codex는 종료하거나
재시작하지 않았다. 실행에 사용한 스크립트 사본은
[실험 디렉터리](../experiments/session-recovery/README.md)에 보존한다.

## 증상과 대상 식별

사용자는 실행 중인 Codex 세션이 `eam-sessions`에서 사라졌고, Codex GUI에서는
다른 터미널에서 열려 있다고 표시된다고 보고했다. 사용자의 필수 조건은 기존
세션을 죽이지 않고 같은 프로세스로 돌아가는 것이었다. 이후 목록에는
`2차점검대응`만 보인다고 보고했다. 당시 목록의 모든 행을 별도 덤프로 확보하지는 않았다.

복구 대상은 다음과 같다. 아래 PID와 경로는 이번 사건의 식별 자료이며 다른
세션이나 재부팅 이후에 재사용할 값이 아니다.

| 항목 | 조사 당시 값 |
|---|---|
| EAM 표시 이름 | `SKU추천엔진` (`display.json`에서 최종 확인) |
| 프로젝트 | `/Users/twinit/workspace/prj-AI에이전트` |
| 지속 세션 디렉터리 | `/Users/twinit/.eam/persistent/codex-20261102-162342-007877000` |
| 런타임 | `/tmp/eam-269f670445325f868ef4df4ba23bb3e9` |
| 세션 내부 ID | `9e4514c81ebb012669141bdb0c5ced66` (Codex 대화 UUID와 별개) |
| EAM 데몬 PID | `3856` |
| Codex PID / 부모 PID | `3857` / `3856` |
| Codex helper PID / 부모 PID | `3990` / `3857` |
| 수명 정책 | `temporary: false`인 일반 지속 세션 |
| Emacs PID | `98644` |
| 복구 버퍼 | `*Codex recovered: prj-AI에이전트*` |

실제 프로젝트 경로에는 macOS의 분해형 한글이 포함돼 있었다. 사람이 다시 입력한
문자열 대신 `session.json`의 `directory` 값을 사용했다.

## 결론: 확인된 실패와 미확정 원인

직접 확인한 실패는 **프로세스가 살아 있는데 런타임의 일반 파일 일부가 없는 상태**였다.
`owner`, `lock`은 경로에서 찾을 수 없었고 `socket`, `control`은 남아 있었다.
이 때문에 세션 검사의 `owner` 읽기가 `ENOENT`로 실패할 수 있었다.
사용자가 받은 오류는 다음과 같다.

```text
eam-persistent--call: {"error":"No such file or directory (os error 2)"}
```

저장 루트와 native 실행 파일은 존재했다. 따라서 이 오류를 저장 루트 전체의
유실이나 native 바이너리 부재로 설명할 수는 없었다. 확인한 소스에서 `session()`은
런타임이 존재하면 `owner`를 읽는다. 대상 런타임의 `owner` 부재는 이 오류를
설명하는 구체적인 경로다. 다만 오류 메시지 자체에는 실패한 경로가 없었고,
해당 호출의 시스템 콜 추적까지 수행한 것은 아니다.

별도로 데몬의 `control`에 직접 `status` 요청을 보냈지만 2초 및 5초 안에 응답하지
않았다. 반면 `socket`으로 화면 연결을 시도하자 즉시 올바른 EAM 헤더가 왔고,
이후 실제 터미널 화면을 수신했다. **상태 조회 실패와 화면 연결 가능 여부가
서로 달랐다.** control이 응답하지 않은 내부 원인은 확정하지 못했다.

`owner`·`lock`이 사라진 주체·시각도 확정하지 못했다. `/tmp` 정리는 가설이며,
OS 정리 기록이나 삭제 주체의 증거를 확보하지 않았다. 런타임 디렉터리의 수정
시각만으로 삭제 원인을 단정하지 않는다. 일반 버퍼 kill 훅은 화면 연결을 닫고
Emacs의 세션 등록을 제거할 뿐, 이 파일들을 삭제하지 않는다.

초기에는 소스의 1초 상태 조회 제한을 보고 일시적인 타임아웃을 유력 원인으로
안내했다. 이후 실제 파일 유실을 확인했으므로, 초기 설명만으로 이 사건의 원인을
단정하면 안 된다. 실행 중인 바이너리는 캐시된 설치본이었고 작업 트리에는 별도
수정이 있었다. 아래 소스 분석은 당시 작업 트리의 동작 설명이며, 설치본의 모든
분기와 완전히 일치함을 재현 검증하지는 않았다.

## 조사 과정과 근거

### 1. 목록이 만드는 생존 판정 확인

관련 코드는 다음과 같다.

- `lisp/eam-app.el`: `eam-app--live-inventory`가 native `manager list-live` 호출.
- `native/src/common.rs`: `session()`이 메타데이터와 런타임 `owner` 검사.
- `native/src/session.rs`: `status()`, `control()`, `info()`, `list-live` 처리.
- `lisp/eam-session-list.el`: inventory의 `sessions`로 목록을 교체.
- `lisp/eam-terminal.el`: 버퍼 kill 시 `eam-terminal--detach` 실행.
- `native/src/transport.rs`: 데몬의 control 처리, 화면 연결과 프레임 프로토콜.

확인한 소스의 `control()`은 응답을 1초 기다린다. `status()`는 control 실패 시
데몬 수명 잠금 등으로 `unavailable`과 `interrupted`를 구분한다. `list-live`는
조회 실패 또는 검증 불가 항목을 `unverified` 경로 배열로 반환하고, 정상
`sessions` 배열에서는 제외한다. `info()`의 알림 파일 읽기 실패도 같은 누락으로
이어질 수 있으므로 상태 소켓 타임아웃만 조사해서는 충분하지 않다.

Emacs 목록은 `sessions`만 행으로 표시하고 `unverified`는 개수로 표시한다.
따라서 실제 Codex가 살아 있어도 행 자체가 없어질 수 있다. 다른 GUI가 보고하는
Codex 대화의 점유 상태는 EAM의 데몬 검증 성공을 보장하지 않는다.

### 2. 기존 버퍼와 일반 attach 경로 시도

먼저 `eam-terminal-persistent-directory`가 있는 기존 버퍼를 찾도록 안내했다.
이 방식은 아직 존재하는 화면 버퍼로 이동할 뿐, kill된 버퍼를 재생성하지 않는다.
사용자는 변화가 없다고 보고했다. 당시 버퍼 kill 여부 자체를 확정하지는 못했다.

이후 `eam-attach` 및 디스크 메타데이터를 읽어 이름·프로젝트·생성 시각을 표시하는
선택 코드를 안내했다. 목록 조회를 우회해 디렉터리를 고를 수는 있었지만,
`eam-persistent--attach`가 다시 `inspect`를 호출하므로 파일 유실 문제를 우회하지
못했다. 사용자가 위의 `ENOENT`를 보고했다.

`eam-resume`이나 `interrupted` 행의 복구는 새 CLI 프로세스를 시작할 수 있어
이번 요구를 충족하지 못한다. 이번 복구에서는 사용하지 않았다.

### 3. 실제 저장 경로와 설치본 확인

사용자가 같은 Emacs에서 실행한 진단 결과:

```elisp
(:storage "/Users/twinit/.eam/" :sessions-exist t :native
 ("/Users/twinit/.eam/native/aarch64-apple-darwin23.6.0/fdb7b44baa29d10b7b414944b4750ebf0b6a86574e4cd09b664d768951cee235/release/eam-runtime"
  :exists t))
```

실행 중인 Emacs의 `eam-directory`가 실제 기준이다. 저장소의 `var` 디렉터리나
기본 `user-emacs-directory`를 실제 설치 경로라고 가정하면 안 된다.

### 4. 메타데이터와 런타임 파일 검사

`~/.eam/persistent/*/session.json`을 읽어 provider, 프로젝트, stopped 상태,
runtime 경로와 필수 파일 존재 여부만 확인했다. 대화 transcript는 읽지 않았다.
대상에는 `events.jsonl`이 있었고, `stopped`는 true가 아니었다.

런타임 디렉터리의 `ls -la` 결과에는 `control`, `socket` 두 Unix 소켓만 있었다.
`owner`, `lock`은 없었다. 이는 `stopped`가 true가 아니라는 사실보다 중요한
구체적 실패 근거였다. 메타데이터의 미종료 표시는 살아 있는 프로세스의 증명은 아니다.

### 5. 실제 프로세스와 소켓 소유자 확인

사용한 읽기 전용 진단의 형태:

```sh
ps -axo pid,ppid,lstart,comm
ps -p 3856,3857,3990 -o pid,ppid,stat,%cpu,time,wchan,comm
lsof -n -U
lsof -n -p 3856
sample 3856 1 1 -file /private/tmp/eam-3856-sample.txt
```

출력은 대상 PID와 runtime 경로로 제한해 확인했다. 샌드박스에서는 `ps`와 Unix
소켓 사용이 제한돼 해당 진단을 권한 확장으로 실행했다. 실패한 최초 소켓 접근은
`PermissionError: [Errno 1] Operation not permitted`였으며, 이것을 대상 데몬의
실패로 해석하지 않았다.

확인된 사항:

- PID 3856은 대상 `socket`, `control` 소켓을 열고 있었다.
- PID 3856은 경로에서 사라진 `lock`과 `daemon.log`의 열린 파일 디스크립터도
  유지하고 있었다. `lsof`에 경로가 표시된다고 현재 경로가 존재한다는 뜻은 아니다.
- 데몬은 PTY master와 세션의 `events.jsonl`을 열고 있었다.
- Codex PID 3857의 부모는 데몬 PID 3856이었고 helper PID 3990도 남아 있었다.
- 샘플 875개 중 873개가 `poll`에 있었다. 일반적인 이벤트 루프 대기와 양립하며,
  이것만으로 정상 상태나 control 실패 원인을 확정할 수 없다.

### 6. control과 화면 채널을 분리해 검사

control은 임시 Unix datagram 소켓을 bind하고 다음 JSON을 보냈다.

```json
{"id":"9e4514c81ebb012669141bdb0c5ced66","action":"status"}
```

`connect`+`send` 방식의 2초 조회와 `sendto` 방식의 5초 조회 모두 응답이 없었다.
`stop`·`persist` 요청은 보내지 않았다. control이 왜 응답하지 않는지는 미해결이다.

화면 채널은 Unix stream으로 `socket`에 접속한 뒤 처음 30바이트를 받았다.

```text
H\x00\x00\x00\x19{"replay_complete":false}
```

이 헤더는 데몬이 새 화면 연결을 수락했다는 증거다. `replay_complete:false`는
전체 과거 화면 재생을 제공할 수 없다는 뜻이며, 대화 기록의 삭제나 현재 Codex의
종료를 뜻하지 않는다. 현재 화면은 터미널 크기 변경으로 다시 그리게 할 수 있었다.

**화면 접속 검사는 순수 읽기만은 아니다.** 데몬의 단일 클라이언트 자리를 잠깐
점유하고 연결/분리 상태를 바꾼다. 이번에는 `temporary:false`를 확인했고 기존
화면 클라이언트가 없는 상태에서 수행했다. quick 세션에 같은 시험을 적용하면
분리 시 CLI 종료를 유발할 수 있으므로 일반화하면 안 된다.

## 실행한 복구

### 1. 상태 검사와 독립적인 화면 클라이언트

`/private/tmp/eam-recover-display.py`를 작성했다. 실행에 사용한 사본은
[Python 스냅샷](../experiments/session-recovery/snapshots/eam-recover-display.py.example)이다.

이 클라이언트는 Codex 프로세스를 실행하지 않는다. 기존 `socket`에 연결하고
다음 EAM 프레임만 처리한다.

| 방향 | 프레임 | 내용 |
|---|---|---|
| 데몬 → 화면 | `H` | JSON 연결 헤더, `replay_complete` |
| 데몬 → 화면 | `O` | 터미널 출력 바이트 |
| 화면 → 데몬 | `I` | 사용자가 실제로 입력한 바이트 |
| 화면 → 데몬 | `R` | rows, columns, xpixel, ypixel의 native-endian u16 네 개 |

모든 프레임은 종류 1바이트 + payload 길이 4바이트(big-endian) + payload다.
입력은 최대 16,384바이트씩 전달한다. 수신 길이에는 16 MiB 상한을 두었다.
헤더를 받기 전에는 키 입력이나 resize를 보내지 않는다. 헤더 후 rows+1 크기와
실제 크기를 순서대로 보내 redraw를 유도했다. 크기 변경은 모델 프롬프트가 아니다.

TTY를 raw 모드로 바꾸고 `SIGWINCH` 시 resize를 전달한다. `Ctrl-]`는 클라이언트
자체에서 소비해 화면만 닫는다. `stop` 요청이나 Codex PID에 대한 신호는 보내지 않는다.

별도의 PTY에서 실제 연결을 검증했다. 검증 코드는 화면 내용을 출력하지 않고
수신 바이트 수와 ANSI 존재 여부만 확인했으며, `Ctrl-]`로 닫았다.

```text
display_bytes_received: 9918
client_exit_code: 0
terminal_redraw_received: True
```

이는 화면 수신과 분리의 검증이다. 사용자 프롬프트 제출이나 모델 응답 검증은 아니다.

### 2. 현재 Emacs의 EAM/Ghostel 버퍼로 연결

처음에는 Terminal 앱에서 Python을 실행하도록 안내했지만, 사용자는 Emacs 버퍼를
요구했다. 이후 현재 Emacs의 서버를 찾아 직접 연결했다.

```text
/Applications/Emacs.app/Contents/MacOS/bin/emacsclient
/var/folders/x1/s36s51555sv3ttn9s44dffvm0000gn/T/emacs501/server
```

`featurep 'eam`, `fboundp 'eam-terminal-start`, `boundp 'eam-terminal--sessions`를
조회해 `(t t t)`를 확인한 뒤 `/private/tmp/eam-recover-emacs.el`을 로드했다.
[Elisp 스냅샷](../experiments/session-recovery/snapshots/eam-recover-emacs.el.example)은 다음을 수행한다.

1. 대상 디렉터리를 가진 살아 있는 화면 버퍼가 있으면 그 버퍼로 이동한다.
2. 없으면 `session.json`에서 원래 프로젝트 경로를 읽는다.
3. `eam-record-terminal`을 nil로 바인딩하고 `eam-terminal-start`로
   `/usr/bin/python3 /private/tmp/eam-recover-display.py`를 실행한다.
4. process filter를 `ghostel--filter`로 설정해 화면 재생을 canonical 기록에
   다시 쓰지 않는다. `eam-terminal-file`도 nil로 둔다.
5. 버퍼에 원래 persistent 디렉터리와 일반 세션 수명 정책을 설정하고
   `*Codex recovered: prj-AI에이전트*`로 이름을 붙인다.

`eam-terminal-start`를 사용했으므로 EAM의 현재 세션 구조, Ghostel 화면, 기존
buffer kill 훅을 재사용한다. 그러나 정상 `eam-persistent--attach`의 모든 부가
설정을 복제한 것은 아니다. 세부 한계는 아래에 별도로 남긴다.

첫 Emacs 연결 시 Python의 `tty.setraw()` 기본 `TCSAFLUSH` 및 복원 시
`TCSADRAIN`이 `termios.error: (4, 'Interrupted system call')`로 실패했다.
수정은 `SIGTTOU` 무시와 설정·복원 모두 `TCSANOW` 사용이었다. Emacs PTY에서
동작하도록 바꿨고 재시도 후 연결이 유지됐다. 정확한 EINTR 발생 신호까지 추적하지는 않았다.
실패 버퍼는 `*EAM recovery diagnostic*`으로 이름을 바꿔 보존했다.

재검증 결과는 `ghostel-mode`, 화면 표시 중, 클라이언트 프로세스 생존,
`Traceback` 부재였다. 당시 Codex PID 3857과 데몬 PID 3856도 그대로 남아 있었다.
사용자의 물리 키 입력과 실제 모델 요청 성공을 별도로 확인한 것은 아니다.

### 3. 현재 Emacs의 목록 조회에 복구 연결 병합

화면 복구만으로 native 검사가 고쳐지지는 않는다. 목록 요구에 따라
`/private/tmp/eam-recover-session-list.el`을 로드했다.
[목록 보정 스냅샷](../experiments/session-recovery/snapshots/eam-recover-session-list.el.example)은
`eam-app--live-inventory`에 `:filter-return` advice를 추가한다.

- 대상 세션 디렉터리를 정확히 비교한다. 비교 시 trailing slash를 정규화한다.
- `eam-terminal--sessions`에 출력 버퍼와 클라이언트 프로세스가 모두 살아 있는
  대상이 있을 때만 보정한다.
- native inventory에 같은 경로가 이미 있으면 추가하지 않는다.
- `session.json`, `display.json`에서 provider·프로젝트·생성 시각·이름을 읽는다.
- 해당 행을 `state:running`, `attached_clients:1`로 추가하고 같은 경로를
  `unverified` 배열에서 제거한다. 이는 **데몬 control의 확인값이 아니라
  복구 화면 클라이언트의 연결에 근거한 임시 표시**다.
- 원래 `eam-session-list--buffer`가 경로를 비교해 복구 버퍼를 찾으므로 목록에서
  `RET`을 눌렀을 때 새 Codex를 실행하지 않고 기존 복구 버퍼로 이동한다.

첫 검증에서는 대상 행이 0개였다. 조사 시 이전 복구 버퍼가 더 이상 존재하지
않았고 세션 등록도 없어졌음을 확인했다. 없어진 이유를 특정하지는 않았다.
살아 있지 않은 화면을 무조건 목록에 넣지 않는 조건은 유지한 채 화면을 다시
연결하고 목록을 재갱신했다.

최종 Emacs 조회 결과:

```elisp
(:matching-rows 1 :name "SKU추천엔진" :state "attached"
 :opens-buffer "*Codex recovered: prj-AI에이전트*" :listed t)
```

이는 재갱신 후 대상 행 하나가 렌더링되고, 행에서 찾는 버퍼가 복구 버퍼라는
프로그램 검사다. 물리적으로 RET 키를 눌러 관찰한 검증과는 구분한다.

## 변경 범위와 임시 복구의 한계

- 기존 Codex·데몬을 종료하거나 재시작하지 않았다. `resume`, `stop`, `persist`
  요청을 보내지 않았고 `session.json`, `owner`, `lock`을 수정하지 않았다.
- 이번 복구 자체는 제품 소스를 변경하지 않았다. `/private/tmp`의 스크립트 생성과
  실행 중 Emacs에 함수·advice를 로드하는 방식이었다. 작업 트리에는 기존의 다른
  미커밋 변경이 있었으므로 이를 이번 복구 변경이라고 섞어 기록하지 않는다.
- advice는 현재 Emacs 프로세스에만 있다. Emacs 재시작으로 사라지고 임시 파일은
  정리될 수 있다. 이 문서와 스냅샷은 이후 기록 요청에 따라 저장소에 보존했다.
- 다른 Emacs, 웹, host 목록의 native 검증은 여전히 실패할 수 있다. 이 방식은
  런타임 파일·control 채널의 근본 복구가 아니다.
- 버퍼 kill 시 화면 연결과 세션 등록이 사라진다. 이번 대상은 일반 세션이므로
  Codex는 유지되지만 목록 보정도 더 이상 행을 추가하지 않는다. 자동 재접속은 없다.
- 정상 attach의 `attach.lock` lease와 `editor.json` 등록을 생략했다. 외부 편집기
  callback, 원격 제어권 전환, caffeine, usage·알림·이벤트 reader 등 정상 attach의
  전체 수명 설정은 검증하지 않았다. 이를 완전한 기능 호환으로 주장하지 않는다.
- 화면 헤더는 세션 ID를 포함하지 않는다. 이번에는 파일 소유권·메타데이터·PID
  계층·열린 소켓 경로로 대상을 확인했지만 임시 클라이언트 자체에는 그 전체
  식별 검사가 없다. 경로만 아는 임의 세션에 실행하는 도구로 배포하면 안 된다.
- 목록 보정은 프로세스 생존을 연결 증거의 대용으로 쓴다. 대기 중인 클라이언트나
  사후 연결 단절까지 정확하게 판정하지 못한다. 검증된 헤더와 heartbeat/EOF를
  추적하는 정식 모델이 필요하다.
- `replay_complete:false`였으므로 과거 스크롤백 완전 복원은 하지 못했다.
  resize로 현재 화면을 다시 그렸을 뿐이다. 별도 provider history는 수정하지 않았다.
- Python 클라이언트는 blocking stdout, 단순 select와 고정 경로를 사용한 응급
  코드다. 제품의 backpressure·큐 상한·lease·인증·timeout 정책을 대신하지 않는다.
- 연결 전 헤더를 영원히 기다릴 수 있는 등 응급 코드의 제한도 있다. 정식 구현에는
  handshake 전체 기한과 실패 후 정리가 필요하다.

## 수동 재적용·해제 시 참고

당시 임시 파일이 남아 있고 같은 대상·일반 세션임을 다시 확인한 경우에만 다음
형태를 사용할 수 있다. 다른 대상에 스냅샷의 하드코딩 값을 그대로 실행하지 않는다.

```elisp
(load-file "/private/tmp/eam-recover-emacs.el")
(load-file "/private/tmp/eam-recover-session-list.el")
```

목록 보정만 제거하려면:

```elisp
(advice-remove 'eam-app--live-inventory
               #'eam-recovery--include-connected-display)
```

advice 제거는 화면 연결이나 Codex를 종료하지 않는다. 버퍼에서 분리할 때는
일반 세션임을 재확인하고 EAM detach 또는 임시 클라이언트의 `Ctrl-]`를 사용한다.
정상 목록·attach를 되살리려는 목적으로 `lock`을 빈 파일로 재생성하지 않는다.
기존 데몬이 잡고 있는 삭제된 파일의 inode와 새 파일의 inode는 다르므로 기존
수명 잠금을 복원할 수 없고, 오히려 잘못된 종료 판정을 만들 수 있다.

## EAM 정식 기능으로 옮길 설계

다음은 제안이며 이번 작업에서 구현하지 않았다. 명령 이름도 확정하지 않는다.

### 판정 정보와 목록

1. `list-live`는 검증 불가 항목도 이름·프로젝트·경로·오류 단계·오류 경로를 가진
   행으로 반환한다. 메타데이터 일부가 손상됐으면 읽을 수 있는 필드만 표시한다.
   누락된 알림 파일이 세션 전체를 지우지 않도록 metadata와 관찰 오류를 분리한다.
2. `running/stopped/interrupted` 생존 상태, `attached/detached` 화면 상태,
   `verified/unverified/recovered` 확인 상태를 분리한다. 확인 실패를 종료나
   detach로 바꾸지 않는다. 이전 정상 관찰에는 시각·오래됨 표시를 붙인다.
3. native inventory와 Emacs의 검증된 연결을 공통 경로/세션 ID로 병합한다.
   이번 advice처럼 `running`을 합성해 근거를 숨기지 않고 `display connected,
   control unavailable` 같은 정보를 별도 필드로 보관한다.
4. 다른 Emacs에 붙은 세션, 로컬 복구 버퍼, 알 수 없는 세션의 RET 동작을 명확히
   구분한다. 복구 가능 행을 선택했을 때 자동 `resume`으로 넘어가지 않는다.

### 진단과 무중단 화면 복구

1. 실제 `eam-directory`와 설치본을 확인하고 session metadata, runtime 소유권·권한,
   파일 종류·symlink, daemon/CLI PID·시작 시각·부모 관계, 열린 소켓을 수집한다.
   대화 본문·환경변수 전체·토큰은 수집하지 않는다.
2. identity 검증 실패와 liveness 조회 실패를 구조화한다. `ENOENT`에는 대상 경로와
   단계가 포함돼야 한다. timeout에는 제한 시간과 마지막 확인 시각을 기록한다.
3. `owner` 또는 `lock` 부재만으로 생존 중인 프로세스를 종료·재시작하거나
   `interrupted`로 확정하지 않는다. PID 재사용과 stale socket도 배제해야 한다.
4. control이 실패해도 검증 가능한 기존 화면 채널에 연결하는 별도 복구 경로를
   Rust runtime에 둔다. 이번 Python 의존성을 제품 기본 경로에 추가하지 않는다.
5. 새 handshake에는 세션 ID, daemon 식별, 프로토콜 버전과 연결 소유권을 포함한다.
   다중/중복 attach를 막는 lease와 peer 확인을 유지한다. 오래된 데몬의 ID 없는
   헤더는 별도의 제한된 호환 복구로 취급해야 한다.
6. 런타임 메타데이터가 부분 유실돼도 화면 복구를 할 수 있도록 정상 검사와 복구
   검사를 구분한다. 모든 세션에 대한 검사를 전역으로 무력화하지 않는다.
7. handshake 성공 후 같은 `eam-terminal` 구조에 연결하고 초안·기존 버퍼 identity를
   가능한 범위에서 재사용한다. 실패하면 새 화면 클라이언트만 정리하며 기존 CLI에
   신호나 종료 요청을 보내지 않는다.
8. quick/수명 정책을 확인하기 전에는 시험 attach 후 detach를 하지 않는다.
   연결 소유권이 불명확하면 자동으로 다른 클라이언트를 밀어내지 않는다.
9. 복구된 연결도 editor endpoint, event reader, 알림, usage, caffeine, 원격 제어
   수명에 통합한다. 임시 복구와 정상 attach의 차이를 숨기지 않는다.

### 파일 수명과 원인 조사 후속

- `/tmp`의 소켓과 일반 파일이 서로 다른 정책으로 정리될 때의 동작을 재현한다.
  macOS 정리 작업이 이번 삭제 원인이라는 결론은 별도 증거가 필요하다.
- owner·launch 정보와 소켓의 저장 위치/수명을 다시 설계한다. 장기 세션에서
  임시 일반 파일을 언제까지 보존할지, 사용자별 runtime 위치를 사용할지 검토한다.
- 수명 잠금 파일의 unlink를 감지하고 경로 존재와 열린 inode의 관계를 진단한다.
  새 파일 생성이 잠금 복원과 동치라고 가정하지 않는다.
- control이 무응답인데 같은 루프의 화면 listener는 동작한 이유를 설치본에서
  조사한다. 메시지 ID·프로토콜·응답 경로·송수신 오류를 분리해 기록한다.
- daemon의 control 수신/응답 실패에 한정된 bounded 진단을 남기되 대화 내용이나
  민감한 launch 환경을 로그로 복사하지 않는다.

### 완료 판정과 필요한 회귀 검증

가짜 CLI와 격리 runtime으로 아래 상황을 먼저 검증하고 실제 설치본에서 확인한다.
테스트가 실제 모델 요청을 만들 필요는 없다.

| 상황 | 기대 동작 |
|---|---|
| 일시적인 control 지연 | 행 유지, 검증 시각/오류 표시, 이후 정상 상태로 복귀 |
| owner만 유실, CLI·데몬 생존 | 원인 경로 표시, 검증 가능한 화면 복구, CLI PID 유지 |
| lock pathname 유실, 기존 fd 유지 | 잘못된 종료 판정·빈 lock 자동 재생성 방지 |
| control 불능, 화면 연결 가능 | 별도 상태와 복구 동작, 기존 Codex에 입력 없이 연결 |
| socket만 남고 데몬 종료 | 복구 실패를 명시, 자동 resume·stop 없음 |
| PID 재사용·ID 불일치·타 사용자 소켓 | 다른 세션 연결 거부 |
| 다른 화면 클라이언트가 연결 중 | 강제 교체하지 않고 소유 위치 안내 |
| quick 또는 수명 정책 불명 | 시험 접속/분리로 세션을 종료시키지 않음 |
| Emacs buffer kill / 재연결 | 일반 CLI PID 유지, 목록과 연결 상태 일치 |
| 헤더 timeout·EOF·잘못된 프레임 | 새 클라이언트만 정리, 기존 세션 유지 |
| replay overflow | 현재 화면 redraw, 과거 화면 제한 명시, 원본 기록 중복 없음 |
| 연속 갱신·복구 재실행 | 중복 행·중복 화면·중복 reader·timer 없음 |
| Emacs 재시작 | 임시 advice 없이도 복구 대상 발견과 무중단 재연결 가능 |
| usage·알림·외부 편집기·웹 전환 | 정상 attach와의 통합 검증 또는 명확한 제한 표시 |

성공 기준은 단순히 버퍼 생성이나 `process-live-p`가 아니다. 세션 identity가 확인된
handshake, 현재 화면 수신, 동일 daemon/CLI PID와 시작 시각 유지, 목록 갱신 후
행 유지, RET의 기존 버퍼 이동, 분리 후 CLI 생존을 확인해야 한다. 실제 사용자
입력 검증과 자동 화면 수신 검증은 결과에서 구분해 기록한다.
