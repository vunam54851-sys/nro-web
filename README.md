# NRO Web Control Center

Bản web độc lập từ NroRustClient. Chỉ cần mang thư mục **NroWeb** sang máy build/deploy; không phụ thuộc thư mục desktop bên cạnh. Backend Rust giữ kết nối TCP tới game và chạy Auto; frontend dùng HTTP/WebSocket để điều khiển. Đóng tab, mất mạng trình duyệt hoặc đăng xuất dashboard không dừng Auto.

## Chạy thử trên Windows

Nếu đã có bản build, nhấp đúp **start_web.cmd**, tạo mật khẩu cho quản trị viên `admin` ở lần đầu (ít nhất 12 ký tự), rồi mở **http://127.0.0.1:8080**. Khi gõ mật khẩu trên Windows sẽ hiện dấu `*`; nhấn Enter, nhập lại rồi Enter để xác nhận. Nếu console ở chế độ Select/Mark, nhấn Esc để thoát chế độ chọn chữ và tiếp tục nhập. Tài khoản dashboard khác tài khoản game. Giữ cửa sổ backend chạy.

Nếu dùng gói `artifacts/NroWeb-windows.zip`, giải nén toàn bộ rồi mở `start_web.cmd`. Gói này không cần Rust hoặc Node.

Build từ mã nguồn với Rust GNU x64, Node 22+ và Python 3:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build_release.ps1
```

Script kiểm thử trước khi build, sau đó tạo các gói trong `artifacts/`. Nếu chưa tải dependency, Cargo cần Internet. Môi trường Windows có script linker dành cho toolchain `stable-x86_64-pc-windows-gnu`.

## Những chức năng có sẵn

- Thêm/sửa/xóa tài khoản, chọn server, kết nối/ngắt từng acc hoặc hàng loạt, tìm kiếm và lọc.
- Xem HP/KI, map/khu, túi/rương, vật phẩm 1581/459, trạng thái và log trực tiếp.
- Chạy/dừng Dùng Nhanh, Mua Nhiều, Gộp, NPC Menu Helper; toàn bộ các trường cài đặt của bốn Auto này.
- Lưu riêng từng acc, áp bản nháp cho acc đã tick hoặc toàn bộ acc; tạo/sửa/xóa/áp preset dùng chung.
- Danh sách server có thể thêm/sửa/xóa. Đổi endpoint của acc đang online có hiệu lực từ lần kết nối tiếp theo.
- NPC/menu/form/shop theo dữ liệu server, chọn vật phẩm shop cho Mua Nhiều, dùng vật phẩm túi, hồi sinh, về nhà, chuyển khu và chat thủ công. Dừng Auto trước khi dùng NPC/túi thủ công.
- Giữ nguyên cơ chế reconnect theo vòng thử và thời gian đợi, tiếp tục Auto/tiến độ sau reconnect, cứu kẹt chết từ desktop. Cấu hình delay mặc định giữ nguyên; nút giảm delay chỉ có hiệu lực khi bạn chủ động chọn và áp dụng.

NPC/menu/form có kiểm tra phiên bản tương tác để ngăn bấm lựa chọn cũ hoặc gửi trùng. Mua/Gộp/NPC giữ cấu hình của lượt đang chạy; dừng và bắt đầu lượt mới để dùng cấu hình mới. Dùng Nhanh và cài đặt reconnect nhận thay đổi ngay.

Gộp/Mua Nhiều/NPC Menu đã có tự trở về map đích bằng **Capsule VIP 194**, đồng bộ với desktop. Chưa có tìm đường đi bộ qua các map. Các Auto chưa triển khai ở desktop không được giả lập trên web.

### Capsule VIP

- **Gộp:** tự đến Đảo Kamê (ID 5). **Mua Nhiều / NPC Menu:** cài ID và tên map trong phần đầu nhóm Cài đặt; mặc định cũng là Đảo Kamê. Nút **Lấy map hiện tại** điền map của acc Online đang xem. Cài đặt này lưu theo acc, áp hàng loạt hoặc preset như các trường khác.
- **Chọn cho Mua Nhiều** trong shop điền cả vật phẩm, NPC và map. Có thể nhập ID NPC thủ công; để trống sẽ dùng NPC đã biết hoặc cặp 1581→56 / 1337→92. Vật phẩm khác cần chọn shop hoặc cấu hình NPC đúng.
- Khi sai map, Auto tạm dừng giao dịch, dùng VIP 194, chọn theo tên trong danh sách server và chờ ID map đích xác nhận. Không chọn theo chỉ số cố định, không tự mua Capsule hoặc dùng Capsule thường 193. Giữ khu server đưa tới, chờ ổn định 1,5 giây rồi tiếp tục lượt Auto cũ.
- Mỗi lần chờ tối đa 10 giây, tổng 3 lần. Thiếu VIP, tên không khớp duy nhất hoặc hết lượt sẽ giữ Paused và tiến độ. Sau khi xử lý, vào **Tổng quan → Thử lại Capsule**; nút chỉ bật khi Online và đang chờ xử lý lỗi di chuyển. **Bắt đầu** tạo lượt mới, còn **Thử lại Capsule** giữ tab/vòng/hạn mức cũ.
- Reconnect giữ số lần đã thử; phản hồi Capsule/menu/ô nhập từ phiên hoặc map cũ không được dùng để giao dịch. Khi chết, ưu tiên cứu chết hiện có; sau xác nhận sống và map mới, Auto quay lại map đích bằng Capsule nếu cần. Dừng/Ngắt/xóa acc hủy ý định di chuyển. Dùng Nhanh không yêu cầu map đích.
- Cấu hình web cũ tự nhận mặc định cho các trường mới. Cấu hình của lượt Auto đang chạy được giữ nguyên; dừng rồi bắt đầu lượt mới để đổi map đích. Nâng cấp backend không tự chỉnh dữ liệu acc đã lưu.

## Deploy chung trên VPS bằng Docker

VPS cần Docker Engine + Compose, RAM đủ cho số tài khoản dự kiến và cho phép kết nối TCP đi tới game. Backend phải là dịch vụ chạy liên tục; hosting serverless chỉ xử lý request không phù hợp.

Tại thư mục NroWeb:

```sh
docker compose build
docker compose run --rm --no-deps app setup --username admin
docker compose up -d
docker compose logs --tail=100 app
```

Lần setup hỏi mật khẩu trên terminal, không truyền mật khẩu trong dòng lệnh. Mặc định chỉ mở cổng trên loopback VPS. Để thử qua máy cá nhân, dùng SSH tunnel `ssh -L 8080:127.0.0.1:8080 user@your-vps`, rồi truy cập http://127.0.0.1:8080.

Để dùng tên miền HTTPS, trỏ DNS về VPS, mở cổng 80/443, thay ví dụ sau bằng tên miền của bạn:

```sh
export NRO_DOMAIN=dashboard.example.com
export NRO_PUBLIC_URL=https://dashboard.example.com
docker compose -f compose.yaml -f compose.production.yaml up -d
```

Caddy tự cấp HTTPS và chuyển tiếp WebSocket. Không cần mở cổng backend ra Internet. Nếu bạn đã có Nginx/Caddy riêng, proxy tới `127.0.0.1:8080`, hỗ trợ WebSocket Upgrade, và đặt `NRO_PUBLIC_URL` đúng tên miền HTTPS đang truy cập. Không đặt URL có đường dẫn con.

## Deploy frontend và backend riêng

**Backend:** build Dockerfile ở gốc NroWeb trên dịch vụ hỗ trợ container/tiến trình lâu dài, kết nối TCP đi, và ổ lưu trữ bền vững. Mount dữ liệu và khóa; lần đầu có thể tạo admin bằng biến môi trường theo phần Railway bên dưới hoặc dùng lệnh `setup`. Chỉ chạy **một instance/replica**, không cho sleep hoặc scale-to-zero. Ví dụ biến công khai:

```text
NRO_BIND=0.0.0.0:8080
NRO_PUBLIC_URL=https://api.example.com
NRO_ALLOWED_ORIGINS=https://dashboard.example.com
NRO_DATA_DIR=/app/data
NRO_KEY_FILE=/app/data/vault.key
```

Dịch vụ có biến `PORT` có thể bỏ `NRO_BIND` để backend lắng nghe `0.0.0.0:$PORT`. Proxy HTTPS phía dịch vụ cần hỗ trợ WebSocket và không ghi query string `/api/ws` vào access log. Nếu có nhiều FE tin cậy, liệt kê origin cách nhau dấu phẩy; không dùng ký tự `*`.

**Frontend:** giải nén `artifacts/NroWeb-frontend.zip`, sửa `config.js`:

```js
window.NRO_CONFIG = { apiBase: "https://api.example.com" };
```

Upload sáu tệp static lên hosting FE; không cần npm/build command. Publish directory là thư mục chứa `index.html`. Có thể deploy trực tiếp `frontend/`, nhưng nên dùng zip để chỉ xuất các tệp cần thiết. Cấu hình HTTPS, MIME JavaScript cho `.mjs`, không cache `config.js`, và security headers theo `frontend/nginx.conf`. Khi tách FE/BE, phiên dashboard được giữ trong `sessionStorage` của tab; mật khẩu game không lưu ở frontend. Reload tab giữ đăng nhập, đóng tab xóa phiên phía trình duyệt (phiên backend tự hết hạn).

Nếu FE cũng dùng Docker:

```sh
docker build -t nro-web-frontend ./frontend
docker run --rm -p 127.0.0.1:8081:80 -e NRO_API_BASE=https://api.example.com nro-web-frontend
```

Đặt reverse proxy HTTPS phía trước FE và thêm origin đó vào `NRO_ALLOWED_ORIGINS` của backend.

## Railway: lần chạy đầu không cần console tương tác

Root Directory **NroWeb**, branch **feat/nro-web-dashboard**, build từ Dockerfile. Dùng một volume gắn **/app/data**, một replica, tắt Serverless. Đặt các biến trên Railway Variables trước khi deploy:

```text
NRO_PUBLIC_URL=https://nromod-production.up.railway.app
NRO_DATA_DIR=/app/data
NRO_KEY_FILE=/app/data/vault.key
NRO_ADMIN_USERNAME=admin
RAILWAY_RUN_UID=0
```

Thêm **NRO_ADMIN_PASSWORD** bằng mật khẩu riêng 12–256 ký tự trong Variables; không đưa giá trị vào Git, Dockerfile hoặc dòng lệnh. Username mặc định là `admin` nếu không đặt. `PORT` do Railway cấp; Docker mặc định 8080 khi chạy ở nơi khác. Không đặt `NRO_BIND` trên Railway để backend tự lắng nghe `0.0.0.0:$PORT`.

Railway mount volume với chủ sở hữu root, trong khi image mặc định dùng user `nro`; `RAILWAY_RUN_UID=0` là cấu hình quyền truy cập volume theo [tài liệu Railway](https://docs.railway.com/volumes#permissions). Docker Compose vẫn dùng user `nro` như trước. Đặt Healthcheck Path **/healthz**; [Railway dùng PORT để healthcheck](https://docs.railway.com/deployments/healthchecks#configure-the-healthcheck-port).

Ở volume trống, backend tự tạo thư mục cha và khóa riêng bằng quyền 0600 trên Linux, hash mật khẩu admin bằng Argon2, ghi vault rồi khởi động HTTP trong cùng tiến trình. Không cần SSH, one-off job, pre-deploy setup hay thao tác tạo admin qua web. Log thành công dạng:

```text
bootstrap: key created
bootstrap: admin created
listening: 0.0.0.0:<PORT>
```

Restart/redeploy đọc khóa và vault hiện có, không ghi đè, không thay đổi admin hoặc acc/preset. Các biến `NRO_ADMIN_*` được bỏ qua hoàn toàn, kể cả thiếu hoặc có giá trị không hợp lệ; có thể xóa `NRO_ADMIN_PASSWORD` khỏi Variables sau khi đã khởi tạo thành công. Lúc này log là `bootstrap: key loaded` và `bootstrap: skipped (already initialized)`.

Nếu chưa có vault mà thiếu/sai biến tạo admin, backend dừng với lỗi cấu hình rõ ràng và không tạo dở khóa/vault. Nếu vault đã có nhưng thiếu khóa gốc, sai khóa hoặc dữ liệu hỏng, backend dừng để bảo toàn dữ liệu; không sinh khóa khác để thay thế hoặc reset admin từ env. Khôi phục khóa/vault đúng từ backup. Lỗi quyền ghi cần kiểm tra biến quyền volume và mount path; không fallback âm thầm sang ổ tạm.

**Nâng cấp Compose cũ:** Compose giữ `NRO_KEY_FILE=/app/secrets/vault.key` và hai named volume hiện có để tiếp tục đọc khóa cũ. Docker image chạy riêng/Railway mặc định dùng khóa cùng `/app/data`. Không đổi đường dẫn khóa của một vault đã có nếu chưa chuyển đúng khóa gốc.

## Render / Koyeb với Supabase (lưu vault từ xa khi không có Persistent Disk)

Nếu chạy trên dịch vụ không có ổ đĩa bền vững (ví dụ Render/Koyeb Free kèm bot tự ping `/healthz`), bạn có thể lưu bản mã hóa `NROVAULT1` của `dashboard.vault` lên **Supabase** và giữ khóa giải mã trong biến môi trường:

1. Trong **Supabase → SQL Editor**, tạo bảng và bật RLS (chỉ `service_role` đọc/ghi được):

```sql
create table if not exists public.nro_vault (
  id text primary key,
  payload text not null,
  updated_at timestamptz not null default now()
);

alter table public.nro_vault enable row level security;
```

2. Tạo khóa mã hóa AES-256-GCM 32 byte bằng lệnh `nro-web keygen` (hoặc `openssl rand -hex 32`), lưu cẩn thận giá trị `NRO_KEY_HEX` (64 ký tự hex) — **không đưa khóa này vào Git hay lưu lên Supabase**.

3. Đặt các biến môi trường trên Render / Koyeb (Root Directory **NroWeb**, Runtime **Docker**):

```text
NRO_PUBLIC_URL=https://your-app.onrender.com
SUPABASE_URL=https://your-project.supabase.co
SUPABASE_SERVICE_ROLE_KEY=your-service-role-key
NRO_KEY_HEX=64-hex-chars-from-keygen
NRO_ADMIN_USERNAME=admin
NRO_ADMIN_PASSWORD=your-strong-password-12-chars
```

- Tùy chọn: `SUPABASE_VAULT_TABLE` (mặc định `nro_vault`), `SUPABASE_VAULT_ID` (mặc định `default`), hoặc dùng `NRO_KEY_BASE64` thay cho `NRO_KEY_HEX`.
- Khi `SUPABASE_URL` và `SUPABASE_SERVICE_ROLE_KEY` được đặt, backend tự đồng bộ `dashboard.vault` đã mã hóa lên Supabase, tự ping giữ hoạt động Supabase mỗi 12 giờ, và từ chối khởi động (fail closed) nếu thiếu khóa hoặc sai khóa thay vì ghi đè dữ liệu.
- Sau khi container đã tạo admin lần đầu thành công, có thể xóa `NRO_ADMIN_PASSWORD` khỏi Variables.
- Lưu ý: giữ nguyên vault khi container khởi động lại để NroWeb đọc trạng thái phục hồi. Xem quy tắc của từng loại Auto bên dưới.

## Dữ liệu và vận hành

`data/dashboard.vault` chứa thông tin acc/cài đặt được mã hóa AES-256-GCM. Local/Compose giữ khóa ở `secrets/vault.key`; Docker image chạy riêng/Railway mặc định dùng `/app/data/vault.key`, cùng volume dữ liệu. `NRO_KEY_FILE` luôn được tôn trọng nếu đặt rõ. Mật khẩu dashboard lưu dạng Argon2 hash. API không trả lại mật khẩu game. Cần giữ cả dữ liệu **và** khóa khi sao lưu/chuyển máy, và bảo vệ quyền truy cập nơi lưu. Mất khóa sẽ không giải mã được dữ liệu. Source/static/Windows zip không chứa dữ liệu runtime hoặc khóa.

Docker Compose dùng hai named volume `dashboard_data`, `dashboard_keys` để tương thích dữ liệu cũ; Railway chỉ cần volume `/app/data`. Sao lưu lúc backend dừng để nhất quán. `docker compose down` giữ volume; không dùng `down -v` nếu muốn giữ dữ liệu. Không chạy hai backend chung một vault. Không đưa runtime data vào Git hoặc FE hosting.

Setup từ chối ghi đè vault đã tồn tại. Khi dữ liệu hỏng hoặc sai khóa, backend dừng và báo lỗi, không tự tạo dữ liệu rỗng. Khi lưu thất bại, worker và dữ liệu trong bộ nhớ giữ trạng thái trước đó.

Khởi động lại backend giữ tài khoản, preset và cài đặt; acc bật “Tự kết nối khi backend khởi động” sẽ kết nối lại. Các đợt Auto Giao Dịch đang chạy được lưu cùng tiến độ đã xác nhận. Nếu một lượt không đủ bằng chứng chuyển đồ, Auto ghi log và bỏ qua acc đang giao dịch để tiếp tục với acc kế tiếp. Lượt này không được tính thành công và không tự gửi lại.

Với các Auto khởi chạy bằng nút **Chạy** trên dashboard, NroWeb lưu ý định chạy theo từng acc. **Farm Quái** không bật dùng item theo lịch hoặc vứt đồ sẽ tự kết nối và khởi động lại từ cấu hình hiện tại; các bộ đếm của lần chạy trước không được khôi phục. Các Auto khác, hoặc Farm Quái có cấu hình tác động tới hành trang, hiện **Chờ đối soát**: hãy kiểm tra số vật phẩm và hạn mức còn lại trước khi bấm **Chạy**. Không tự phát lại lệnh mua, đổi, dùng vật phẩm hoặc gọi Rồng. **Dừng**, **Ngắt kết nối** và xóa acc hủy trạng thái khôi phục. Reconnect mạng trong cùng tiến trình vẫn dùng cơ chế riêng để giữ tiến độ.

### Tự khôi phục Auto đã dừng

Sau khi bạn bật một Auto, mọi lần Auto **tự dừng** đều được theo dõi riêng từng acc. Sau 20 giây dừng, tool bắt đầu lượt mới bằng cấu hình đã lưu và đặt lại bộ đếm đợt/vòng, kể cả khi lượt trước đã đủ hạn mức. Thử bật lại tối đa 2 lần, mỗi lần dừng tiếp sẽ chờ 20 giây; nếu vẫn chưa chạy được thì reconnect riêng acc đó và bật lại Auto. Chạy ổn định liên tục 20 giây sẽ làm mới ngân sách thử. Các vòng phục hồi tiếp tục cho tới khi bạn bấm Dừng/Ngắt.

**Dừng, Ngắt, xóa acc** hủy ý định khôi phục. Sai mật khẩu/bị khóa vẫn dừng báo lỗi. Nhân vật chết, đăng nhập lại, chờ NPC hoặc Capsule ở trạng thái tạm dừng dùng luồng chờ riêng; không bị cơ chế này khởi động lại. Phần chi tiết acc hiển thị đếm ngược và số lần đã thử. Đây là phục hồi trong cùng tiến trình; khi backend khởi động lại, NroWeb áp dụng quy tắc riêng ở trên.

### JSON tài khoản và lưu đè preset

- Nút **Import / Export JSON** nằm trên thanh thao tác danh sách tài khoản. Xuất toàn bộ hoặc acc đã tick; file gồm mật khẩu game, server, preset và cấu hình riêng, dùng được giữa desktop và web. File không chứa tài khoản quản trị, khóa vault hoặc phiên đăng nhập dashboard.
- Chọn file để kiểm tra trước, xem số acc thêm/cập nhật rồi **Xác nhận nhập và lưu**. Trùng ID cập nhật acc; trùng mã preset/server cập nhật cấu hình tương ứng. Acc trong file bị ngắt Auto/kết nối và ở Offline sau khi nhập; không tự kết nối ngay. Chỉ nhập file từ nguồn bạn tin cậy vì file có thể đổi cả server và preset đang dùng.
- Giới hạn file 16 MiB, tối đa 1000 acc trong dashboard; JSON sai hoặc cấu hình không hợp lệ bị từ chối trước khi ghi vault. Xuất JSON chứa mật khẩu rõ, nên giữ ở nơi riêng tư.
- Trong **Cài đặt**, chọn preset đích và bấm **Lưu đè preset đang chọn**. Cấu hình bản nháp được ghi ngay vào vault; acc có cấu hình riêng giữ ghi đè riêng cho tới khi bạn áp lại preset.
- Update backend/frontend không ghi đè preset. Railway phải giữ volume `/app/data` và khóa `/app/data/vault.key`; không thay volume hoặc xóa vault khi cập nhật. JSON export là bản sao lưu có thể chuyển sang deployment khác.

### Tự vứt đồ và bổ sung phiếu giảm giá

Hai chức năng mới mặc định **tắt** để cấu hình cũ không tự phát sinh giao dịch. Bật rồi **Áp dụng** cho từng acc hoặc lưu/áp preset cho các acc cần dùng.

- **Chung & khôi phục → Tự vứt đồ:** danh sách ID mặc định `[1436]` (Hộp thánh tôn), delay 600 ms, danh sách chỉnh được. Chỉ chạy cùng một Auto đang bật, khi nhân vật sống và map đã sẵn sàng. Vứt cả chồng vật phẩm trong túi; không đụng đồ đang mặc. Tool gửi yêu cầu, kiểm tra lại ID/ô túi/số lượng khi server hỏi xác nhận, rồi chờ túi cập nhật; không tự trừ đồ trong bộ nhớ. Dừng/Ngắt hủy yêu cầu đang chờ. Sau ba lần hết thời gian chờ, nghỉ 30 giây rồi mới thử lọc tiếp; Auto chính vẫn được tiếp tục.
- **Gộp → Tự mua phiếu giảm giá 459:** khi tổng phiếu trong túi bằng 0, tạm dừng Gộp, nhảy tới Santa 39 ở map đích, chọn **Tiệm hồng ngọc tại vị trí thứ hai (index 1)** rồi tìm 459 trong tab **Quy đổi**. Chỉ mua sau khi xác minh đúng menu/shop; bật cơ chế `muanhieu`, mỗi đợt mặc định 1.000 phiếu, mục tiêu trong túi mặc định 100.000, delay 600 ms. Có thể chỉnh mục tiêu, số lượng mỗi đợt và delay; đợt cuối chỉ mua phần còn thiếu.
- Chờ số phiếu thực tế trong túi tăng sau mỗi đợt, không đếm số lệnh gửi là số phiếu đã nhận. Mua đủ sẽ **bắt đầu lượt Gộp mới**, đặt lại tiến độ tab/vòng theo cấu hình đang lưu.
- Thiếu Santa, thiếu tài nguyên, đầy túi, menu sai hoặc quá thời gian chờ: ghi log, **bỏ qua bước mua phiếu và bắt đầu lượt Gộp mới**, không kẹt ở bước bổ sung. Nếu đã gửi số lượng mà túi chưa cập nhật thì không phát lại lệnh mua đó. Mặc định nghỉ bổ sung 60 giây trước khi thử lại nếu phiếu vẫn bằng 0; thời gian này chỉnh được và giữ qua các lần watchdog tự bật lại Auto trong cùng tiến trình. Bấm Dừng rồi Bắt đầu chủ động cho phép thử lại ngay.
- Reconnect bỏ menu/ô nhập/xác nhận vứt đồ của phiên cũ. Bước mua phiếu kiểm tra lại túi và mở lại Santa trước khi gửi số lượng mới. Các cài đặt này lưu trong preset, cấu hình acc và file JSON import/export như các trường khác.

Hiện là mô hình một chủ dashboard, nhiều phiên đăng nhập của chủ đó. Có lớp xác thực, API, lưu trữ và worker tách riêng để mở rộng; đa người dùng vẫn cần thêm owner_id, phân quyền từng acc, kho khóa riêng, quota và kiểm thử cách ly. Không mở đăng ký công khai trên bản này.

## Kiểm thử và mã nguồn

```sh
sh scripts/test.sh
```

Windows dùng `scripts/run_tests.ps1`. Kiểm thử bao gồm parser/packet, thời gian chờ/retry/death recovery, giữ tiến độ Auto, API/auth/CSRF/CORS, WebSocket thật, lưu thất bại, mã hóa, CRUD/preset, schema đủ trường cài đặt và logic frontend. Các fixtures dùng dữ liệu giả, không truy cập tài khoản game thật.

- `backend/src/`: HTTP, WebSocket, auth, encrypted vault.
- `crates/`: protocol/core/Auto được mang sang độc lập.
- `frontend/`: giao diện static, không cần Node runtime khi deploy.
- `deploy/`, `compose*.yaml`, `Dockerfile`: các cấu hình deploy.
- `artifacts/`: source snapshot, FE zip và gói chạy Windows sau build.

Container chạy user không phải root. Docker build cũng chạy frontend/Rust tests trước release build. Nền tảng game chạy trong backend, không chạy trong browser hoặc Sites hosting.

## Kết quả xác minh bản bàn giao

- 152 kiểm thử Rust và 9 kiểm thử frontend đạt, không có cảnh báo biên dịch. Bao gồm bootstrap volume trống/khóa có sẵn, bỏ qua env khi restart, bảo toàn vault/khóa, Capsule VIP, reconnect và API.
- Launcher Windows đặt UTF-8 và dùng bước nhập mật khẩu có dấu `*`. Đã kiểm thử nhánh mật khẩu ngắn/không khớp/hủy/lỗi CLI, cùng luồng gọi executable thật qua stdin với dữ liệu Unicode giả.
- Bản release Windows đã chạy thử qua HTTP với dữ liệu giả: setup, chống ghi đè, healthcheck cổng tùy chỉnh, cookie login, bearer login từ origin FE riêng, CORS/CSRF, lưu cài đặt qua restart và xóa tài khoản.
- Bản sửa Railway đã chạy acceptance cục bộ với executable thật và stdin đóng: volume trống, tạo admin từ env, login, PORT, log không lộ mật khẩu, restart giữ nguyên byte khóa/vault và tài khoản, thiếu/sai env sau setup không reset admin. Đăng nhập thật trên Railway cần người vận hành đặt Variables và redeploy commit mới.
- WebSocket thật, vé một lần, đóng phiên sau logout và giữ worker sau logout đã được kiểm thử tự động.
- Hai cấu hình Compose đã qua `docker compose config --quiet`.
- Chưa chạy Docker build/container: Docker daemon trên máy bàn giao chưa hoạt động. Chưa kiểm tra giao diện bằng trình duyệt vì browser host không kết nối được. Chưa deploy lên dịch vụ thật hoặc đăng nhập tài khoản game thật bằng bản web này.
