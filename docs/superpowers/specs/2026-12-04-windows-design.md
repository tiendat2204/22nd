# 22nd trên Windows — thiết kế

Ngày: 2026-12-04. Trạng thái: **đã duyệt** (chủ dự án 2026-12-04: "oke làm theo orca đi"). Bổ sung cho `2026-12-02-22nd-design.md` (spec gốc ghi "Windows: không phải mục tiêu v1"; chủ dự án đổi quyết định này ngày 2026-12-04).

## Ý định và lý do

Chủ dự án dùng 22nd hằng ngày ở công ty (Mac) và cần dùng cùng app trên máy nhà (Windows). Trên Windows, `claude` và `codex` chạy **trực tiếp trong PowerShell / Windows Terminal**, không qua WSL. Chủ dự án yêu cầu **làm theo cách Orca làm trên Windows**. Khảo sát: `docs/superpowers/research/2026-12-04-orca-windows.md`.

Thành công = trên máy Windows, 22nd làm được những gì đang làm trên Mac: terminal sống sót khi đóng app, nhóm tab, launcher, Cmd+F (Ctrl+F), CHANGES, nhiều tài khoản Claude/Codex + quota, thông báo, giữ máy không ngủ, nhẹ RAM.

## Mục tiêu

1. Build và chạy native trên Windows 10/11 x64 (`x86_64-pc-windows-msvc`), cùng một workspace Rust với bản macOS.
2. Bản macOS không đổi hành vi; phần dùng chung (UI, git, layout, nhóm tab, tìm kiếm, quota Codex, chính sách thông báo) chỉ có một bản code.
3. Đủ tính năng như macOS, giao theo 4 đợt (W1–W4), đợt nào cũng dùng được.

## Không phải mục tiêu

- WSL (terminal WSL, repo trong WSL), Git Bash làm shell mặc định (có thể chọn tay sau), Windows ARM64 (để sau), Linux.
- Chuyển session sang daemon mới khi nâng cấp (macOS có; Windows làm như Orca, xem W2).
- Ký số bộ cài (bản dev không ký, như kênh dev của Orca).

## Phản mục tiêu (thất bại dù chạy được)

- Bản macOS bị hỏng hoặc chậm đi vì phần Windows.
- Đóng app trên Windows làm mất terminal (trừ chế độ tạm không daemon đã có cảnh báo).
- Tắt nhầm process không phải do 22nd mở.
- Đọc thông tin đăng nhập ngoài ngoại lệ quota đã duyệt; ghi vào cấu hình Claude/Codex.
- RAM lúc nghỉ vượt 150 MB (app + daemon).

## Ràng buộc

- Mọi quy tắc của spec gốc giữ nguyên (thông tin đăng nhập, không ghi cấu hình agent, không tắt process lạ, test không đụng thư mục thật).
- **Ngoại lệ quota Claude mở rộng cho Windows (chủ dự án duyệt 2026-12-04, "theo cách Orca"):** trên Windows không có Keychain; 22nd đọc `claudeAiOauth.accessToken` từ `<thư mục cấu hình của tài khoản>\.credentials.json` (tài khoản hệ thống: `%USERPROFILE%\.claude\.credentials.json`), cùng giới hạn như macOS: token chỉ trong RAM cho đúng lệnh gọi, không ghi đĩa, không log, không gửi nơi khác ngoài endpoint usage, có công tắc tắt, lỗi → "—". Chỉ đọc trường đó, theo cách trích xuất có cấu trúc đã dùng cho Keychain.
- Build và test thật cho Windows phải chạy trên Windows (Orca cũng chỉ build Windows native trên runner Windows). Trên Mac chỉ kiểm tra biên dịch được (`cargo check --target x86_64-pc-windows-msvc`).

## Các hướng đã cân nhắc

- **A. Bản Windows đầy đủ như Orca, 4 đợt (đã chọn).** Phần riêng cho từng hệ điều hành nằm sau các trait đã có (Backend, PTY, kill, probe, notifier, power, credential source); phần còn lại dùng chung.
- B. Chỉ terminal trong app, không daemon: bỏ vì mất tính năng chủ dự án coi trọng nhất (terminal sống sót khi đóng app).
- C. Chạy 22nd trong WSL: bỏ vì chủ dự án chạy agent native trong PowerShell.

## Thiết kế (phần đã chốt theo Orca)

**Terminal (W1).** ConPTY. `portable-pty` (đã có trong workspace) hỗ trợ ConPTY; crate `term` cần một lớp PTY theo hệ điều hành (macOS giữ code `libc` hiện tại). Shell mặc định: `pwsh.exe` nếu có trên PATH, không thì `powershell.exe` (System32, đường dẫn tuyệt đối), cuối cùng `%ComSpec%`; chạy với `-NoLogo`. Biến môi trường thêm `TERM_PROGRAM=22nd`, `COLORTERM=truecolor`. Header pane trên Windows hiện prompt kiểu PowerShell (`PS C:\…>`) thay cho prompt zsh. **Tích hợp shell như Orca:** PowerShell khởi chạy với `-NoLogo -NoExit -EncodedCommand <script>`; script nạp `$PROFILE` của user như bình thường rồi bọc hàm `prompt` để phát OSC 7 (thư mục hiện tại) và OSC 133 (ranh giới lệnh) — dùng cho tab mới cùng thư mục, header pane và nhận biết RUN/WAIT. Không ghi file nào vào profile của user. `cmd.exe` không có tích hợp này (header chỉ hiện thư mục lúc mở).

**Daemon (W2).** Cùng giao thức postcard (PROTOCOL_VERSION hiện tại) qua **named pipe** `\\.\pipe\22nd-v<protocol>-<hash user SID>` thay cho Unix socket; chỉ user hiện tại truy cập được (DACL). Dữ liệu ở `%APPDATA%\22nd\` (thay `~/Library/Application Support/22nd`), `TWENTY2ND_HOME` vẫn ghi đè được. Daemon chạy tách khỏi app (detached process), sống sót khi đóng app.
**Nâng cấp trên Windows (như Orca):** không chuyển session; mỗi phiên bản giao thức có daemon riêng chạy song song. *(Lựa chọn của trợ lý, theo Orca:)* hai bản build cùng giao thức dùng chung pipe, app mới gắn vào daemon đang chạy (bản sửa daemon chỉ có hiệu lực khi daemon đó thoát vì hết session hoặc khởi động lại máy). Khi giao thức khác, app liệt kê các pipe `22nd-v*` của user (`\\.\pipe\*`); session trên daemon cũ hiện thành tab giữ chỗ "đang chạy trên bản cũ — mở lại để chạy bản mới", không gắn vào được; daemon cũ tự thoát khi hết session. App chỉ nói một phiên bản giao thức. File exe của daemon được chép sang `%LOCALAPPDATA%\22nd\daemon\<build>\` trước khi chạy để bộ cài cập nhật không vướng file đang khoá.

**Tắt process (W1–W2).** Mỗi session chạy trong một **Job Object** (kill-on-close). Daemon chết thì các session của nó chết theo — giống macOS (PTY đóng thì shell nhận SIGHUP); không thiết kế khôi phục session mồ côi. Đóng session = terminate job, chờ xác nhận hết process như macOS. Không bao giờ gọi `taskkill` lên PID ngoài job của 22nd.

**Nhận biết agent (W2).** Duyệt cây process của session bằng ToolHelp32 snapshot (`windows-sys`), tìm `claude`/`codex`: `claude.exe`/`codex.exe` theo tên, còn `node.exe` thì đọc command line (PEB qua `NtQueryInformationProcess`, process không đọc được thì bỏ qua) để nhận script claude/codex; kết hợp phát hiện RUN/WAIT từ output như macOS. Tối thiểu Windows 10 1809 (bản đầu tiên có ConPTY). **Không** dùng hook của agent như Orca (spec cấm ghi vào cấu hình Claude/Codex).

**Tài khoản (W3).** Như Orca: mỗi pane được đặt `CLAUDE_CONFIG_DIR` / `CODEX_HOME` theo tài khoản đang chọn lúc mở pane; không dùng shim trên Windows. Launcher / ⌘⌥T tương đương (Ctrl+Alt+T…) mở pane mới với biến đúng tài khoản. Thư mục tài khoản ở `%APPDATA%\22nd\accounts\…`; cấu hình dùng chung giữa các tài khoản bằng **junction** (thư mục) và hard link hoặc copy-khi-đồng-bộ (file) thay cho symlink. Ghi nhận tài khoản của session (status line, cảnh báo Remove/Log out) dùng biến đã đặt lúc mở pane.

**Quota (W3).** Claude: token từ `.credentials.json` (ngoại lệ ở trên), gọi `GET https://api.anthropic.com/api/oauth/usage` bằng HTTP client trong process hoặc `curl.exe` của System32 (header qua stdin như macOS). Codex: `codex app-server` như macOS.

**Thông báo và giữ máy không ngủ (W4).** Toast Windows qua WinRT với AppUserModelID của 22nd (cần shortcut Start Menu do bộ cài tạo); giữ máy không ngủ bằng `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` khi có agent RUN. Chính sách (khi nào báo) dùng chung crate `notify`.

**Phím tắt.** Trên Windows, ⌘ → Ctrl; các tổ hợp trùng phím terminal quan trọng (Ctrl+C, Ctrl+D, Ctrl+W khi shell cần) được xử lý theo kiểu Windows Terminal: Ctrl+Shift+… cho lệnh app. Bảng phím cụ thể do builder đề xuất, chủ dự án duyệt ở W1.

**Git.** `git.exe` tìm trên PATH khi khởi động, lưu đường dẫn tuyệt đối; thêm `GCM_INTERACTIVE=never` cạnh `GIT_TERMINAL_PROMPT=0`; tắt process git bằng Job Object thay cho process group.

**File quyền riêng tư.** Thay chmod 0600 bằng file mặc định trong `%APPDATA%` (đã chỉ của user) — chỗ nào cần chặt hơn (token pipe, lock) đặt DACL.

**Đóng gói (W4).** Bản portable `.zip` (22nd.exe + 22nd-daemon.exe + icon) từ W1; bộ cài NSIS (hoặc cargo-wix MSI, builder chọn) ở W4 tạo shortcut Start Menu (cần cho toast). Không ký số. Icon: dùng lại hình icon A, xuất `.ico`.

**Build và test.**
- Trên Mac: `cargo check --target x86_64-pc-windows-msvc` cho cả workspace là cổng bắt buộc của mọi track.
- Workflow GitHub Actions `windows-latest` (build + test) được viết sẵn; chạy khi tài khoản hết khoá billing.
- Build, chạy test và kiểm tra tay thật trên máy Windows của chủ dự án; cuối mỗi đợt có danh sách kiểm tra tay.

## Các đợt

- **W1:** workspace biên dịch cho Windows; terminal PowerShell qua ConPTY trong app (chế độ không daemon có cảnh báo); Job Object; git; phím tắt Windows; bản `.zip`.
- **W2:** daemon qua named pipe, terminal sống sót khi đóng app, nhận biết agent, nâng cấp chạy song song.
- **W3:** tài khoản bằng biến môi trường + junction, quota Claude (`.credentials.json`) và Codex.
- **W4:** toast, giữ máy không ngủ, bộ cài, đo RAM trên Windows, README phần Windows.

## Lựa chọn của trợ lý sau builder check (chủ dự án duyệt chung "làm theo Orca")

- **Vòng kiểm tra trên Windows:** agent chỉ có Mac; mọi track qua cổng `cargo check --target x86_64-pc-windows-msvc` + unit test logic thuần (mock sau trait). Đầu W1 có một **spike nhỏ** (ConPTY + PowerShell + gõ tiếng Việt) để chủ dự án chạy trên máy Windows sớm; cuối mỗi đợt có danh sách kiểm tra tay ngắn. Nếu chủ dự án mở session Claude Code trên máy Windows, vòng lặp build/test chuyển sang đó.
- **Gõ tiếng Việt (Unikey/EVKey/bộ gõ Windows):** là tiêu chí nghiệm thu của W1 (kiểm tra tay), không chặn việc build; nếu hỏng thì sửa trong W1 trước khi sang W2.

## Để builder quyết

Chọn crate cho named pipe / WinRT (`windows` / `windows-sys` / `interprocess`), cách trừu tượng hoá PTY trong crate `term`, NSIS hay MSI, bảng phím tắt cụ thể (đưa chủ dự án duyệt), font fallback cho tiếng Việt trên Windows, cách đo RAM trên Windows.
