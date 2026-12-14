"""Generate the checked-in web form schema. Reads only NroWeb core source."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
def f(key, label, kind="number", minimum=0, maximum=1_000_000, options=None, help=None):
    result = dict(key=key, label=label, type=kind)
    if kind in ("number", "nullable_number"): result.update(min=minimum, max=maximum)
    if options is not None: result["options"] = options
    if help: result["help"] = help
    return result
def b(key, label): return f(key,label,"boolean")
def delay(key,label,minimum=50): return f(key,label,minimum=minimum,maximum=60_000)
def group(title, fields): return dict(title=title,fields=fields)
def destination(): return group("Tự đến map bằng Capsule VIP 194",[
f("destination.map_id","ID map đích",minimum=0,maximum=255),
f("destination.map_name","Tên map trong Capsule","string",help="Tên chọn đích; ID xác nhận đã tới. Giữ khu server đưa đến. Mặc định Đảo Kamê (5).")])
routes=[[0,"Tiếp tab kế / hoàn tất"],[1,"Bánh"],[2,"Hồng Ngọc"],[3,"Điểm"],[4,"Zeno"]]
points=[[0,"10.000.000 điểm"],[1,"5.000 điểm"],[2,"3.000 điểm"],[3,"200 điểm"],[4,"50 điểm"]]
stop=[[1,"Đủ số đợt đã đặt"],[2,"Theo tài nguyên / điều kiện"]]
schema=[
dict(key="general",title="Chung & khôi phục",groups=[group("Kết nối và hồi phục",[
f("client_version","Phiên bản client","string"),b("auto_reconnect","Tự kết nối lại khi rớt mạng"),f("max_reconnect_retries","Số lần thử reconnect tối đa",minimum=1,maximum=100),f("reconnect_wait_minutes","Đợi giữa các vòng thử (phút)",minimum=1,maximum=1440),b("auto_recover_stuck_dead","Cứu kẹt chết: hồi sinh, về nhà, reconnect"),b("auto_revive_on_dead","Hồi sinh tại chỗ khi chết (khi tắt cứu kẹt chết)"),b("auto_return_town_on_dead","Về nhà khi chết (khi tắt cứu kẹt chết)"),f("watched_item_ids","ID vật phẩm theo dõi thêm","array",help="Ngăn cách các ID bằng dấu phẩy. Túi luôn theo dõi 1581 và 459.")])]),
dict(key="auto_mua_nhieu",title="Mua Nhiều",groups=[group("Mua theo đợt",[
f("target_item_id","ID vật phẩm",minimum=-1,maximum=32767),f("target_item_name","Tên vật phẩm","string"),f("target_buy_type","Loại tiền",options=[[0,"Vàng"],[1,"Ngọc"],[3,"Vật phẩm đặc biệt"]]),f("batch_quantity","Số lượng mỗi đợt",minimum=1,maximum=1000),f("target_batches","Số đợt (0 = liên tục)"),delay("delay_ms","Delay mỗi đợt (ms)"),b("hide_client_input","Ẩn ô nhập của Auto"),b("auto_stop_on_error","Dừng khi server báo thiếu tài nguyên / đầy túi")])]),
dict(key="auto_dung_nhanh",title="Dùng Nhanh",groups=[group("Dùng vật phẩm",[
delay("delay_ms","Delay mỗi lượt dùng (ms)",5),f("batch_size","Số gói mỗi nhịp (1–4)",minimum=1,maximum=4,help="Mức 1: 5ms × 1 (~200 gói/s). Mức 2: 5ms × 2 (~400 gói/s)."),f("item_ids","ID vật phẩm dùng xoay vòng","array"),b("continuous_run","Hết đồ thì chờ có đồ mới"),b("stop_on_bag_full","Dừng khi đầy hành trang"),b("auto_remove_when_empty","Bỏ vật phẩm khỏi danh sách chạy khi hết"),b("follow_banh","Cho phép tiếp Hồng Ngọc theo tab Bánh của Gộp")])]),
dict(key="auto_gop",title="Gộp · Chung / Bánh / HN / Điểm / Zeno",groups=[
group("Quy trình chung",[f("run_tab","Phần cần chạy",options=[[0,"Quy trình Chung"],[1,"Chỉ Bánh"],[2,"Chỉ Hồng Ngọc"],[3,"Chỉ Điểm"],[4,"Chỉ Zeno"]]),b("hide_ui","Ẩn hộp thoại client của Auto"),b("auto_chat_mua_nhieu","Tự bật mua số lượng lớn"),b("pipeline_buy_banh_hn","Gửi thẳng mua Bánh/HN không chờ ô nhập (bỏ ping)"),b("enable_banh","Bật Bánh"),f("order_banh","Thứ tự Bánh",minimum=1,maximum=4),b("enable_hn","Bật Hồng Ngọc"),f("order_hn","Thứ tự Hồng Ngọc",minimum=1,maximum=4),b("enable_diem","Bật Điểm"),f("order_diem","Thứ tự Điểm",minimum=1,maximum=4),b("enable_zeno","Bật Zeno"),f("order_zeno","Thứ tự Zeno",minimum=1,maximum=4),delay("delay_between_tabs_ms","Nghỉ giữa các tab (ms)"),f("target_workflow_loops","Số vòng quy trình (0 = liên tục)")]),
group("Bánh · NPC 92",[f("target_item_id_banh","ID Bánh",minimum=0,maximum=32767),f("batch_qty_banh","Số lượng mỗi đợt",minimum=1,maximum=1000),f("target_batches_banh","Số đợt (0 = liên tục)"),delay("delay_buy_banh_ms","Delay mua Bánh (ms)"),f("stop_condition_banh","Điều kiện dừng",options=[[1,"Đủ số đợt"],[2,"Đạt mốc Bánh trong túi"]]),f("target_item_count_banh","Mốc Bánh trong túi",minimum=1,maximum=2_147_483_647),delay("delay_use_banh_ms","Delay dùng Bánh / tiếp HN (ms)",5),f("use_banh_batch_size","Số gói dùng Bánh / tiếp HN mỗi nhịp (1–4)",minimum=1,maximum=4,help="Mức 1: 5ms × 1 (~200 gói/s). Mức 2: 5ms × 2 (~400 gói/s)."),b("auto_use_ruby_box_banh","Tự dùng Rương HN khi thiếu Hồng Ngọc"),f("ruby_box_use_quantity_banh","Số lượt dùng HN để tiếp tài nguyên",minimum=1,maximum=2_147_483_647),f("parallel_ruby_box_banh","Vừa mua Bánh vừa dùng Rương HN song song","boolean",help="Khi thiếu Hồng Ngọc, mở Rương HN song song với nhịp mua Bánh (khóa bộ đếm in_flight, không dùng lố).")]),
group("Hồng Ngọc · NPC 56",[f("target_item_id_hn","ID Rương Hồng Ngọc",minimum=0,maximum=32767),f("batch_qty_hn","Số lượng mỗi đợt",minimum=1,maximum=1000),f("target_batches_hn","Số đợt (0 = liên tục)"),delay("delay_buy_hn_ms","Delay mua / dùng HN (ms)"),b("auto_use_hn","Tự dùng HN sau khi mua"),f("stop_condition_hn","Điều kiện dừng",options=stop),b("enable_routing_hn","Bật chuyển nhánh"),f("route_when_condition_hn","Khi chuyển nhánh",options=[[1,"Đủ số đợt"],[2,"Thiếu tài nguyên / đầy túi"]]),f("route_target_tab_hn","Chuyển đến",options=routes[1:]),delay("route_delay_hn_ms","Nghỉ trước khi chuyển nhánh (ms)",0)]),
group("Điểm · NPC 66",[f("point_index","Mốc đổi điểm",options=points),f("target_batches_diem","Số lượt (0 = liên tục)"),delay("delay_diem_ms","Delay đổi điểm (ms)"),f("stop_condition_diem","Điều kiện dừng",options=[[1,"Đủ số lượt"],[2,"Không đủ điểm cho mốc đã chọn"]])]),
group("Zeno · NPC 18",[f("batch_qty_zeno","Số lượng mỗi đợt",minimum=1,maximum=2_147_483_647),f("target_batches_zeno","Số đợt (0 = liên tục)"),delay("delay_zeno_ms","Delay đổi Zeno (ms)"),f("route_target_when_done_zeno","Chuyển đến khi đủ đợt",options=routes),f("route_target_when_lack_zeno","Chuyển đến khi thiếu vé",options=routes),delay("route_delay_zeno_ms","Nghỉ trước khi chuyển nhánh (ms)",0)])]),
dict(key="npc_menu_helper",title="NPC Menu & Spy",groups=[group("NPC Điểm / Zeno",[
f("selected_tab","Chức năng",options=[[0,"Đổi Điểm · NPC 66"],[1,"Đổi Zeno · NPC 18"]]),b("hide_ui","Ẩn hộp thoại client của Auto"),b("is_spy_enabled","Theo dõi menu NPC trong log"),b("is_log_to_file","Ghi menu vào file log trên backend"),f("point_index","Mốc đổi Điểm",options=points),f("target_batches_banh","Số lượt đổi Điểm (0 = liên tục)"),delay("delay_banh_ms","Delay đổi Điểm (ms)"),f("input_quantity","Số lượng Zeno nhập mỗi đợt",minimum=1,maximum=2_147_483_647),f("target_batches_zeno","Số đợt Zeno (0 = liên tục)"),delay("delay_zeno_ms","Delay đổi Zeno (ms)")])])]
schema[0]["groups"].append(group("Tự vứt đồ khi đang chạy Auto",[
b("auto_discard.enabled","Bật tự vứt đồ trong túi"),
f("auto_discard.item_ids","Danh sách ID vứt","array",help="Mặc định 1436: Hộp thánh tôn. Vứt toàn bộ chồng vật phẩm; không động đồ đang mặc."),
delay("auto_discard.delay_ms","Nghỉ giữa các lần vứt (ms)",100)]))
for section in schema:
    if section["key"] == "auto_gop":
        section["groups"].insert(0,group("Tự mua phiếu giảm giá 459 khi hết",[
            b("coupon_refill_enabled","Tự mua phiếu tại Santa 39 khi Gộp còn 0 phiếu"),
            f("coupon_target","Mục tiêu phiếu trong túi",minimum=1),
            f("coupon_batch","Số phiếu mỗi đợt",minimum=1,maximum=1000),
            delay("coupon_delay_ms","Nghỉ giữa các đợt mua (ms)"),
            f("coupon_retry_seconds","Nghỉ trước lần bổ sung tiếp theo (giây)",minimum=10,maximum=3600,
              help="Thiếu Santa/tài nguyên hoặc lỗi shop: bỏ qua mua, chạy lượt Gộp mới. Chỉ tính số phiếu server đã cập nhật vào túi.")]))
for section in schema:
    if section["key"] in ("auto_mua_nhieu","npc_menu_helper"):
        section["groups"].insert(0,destination())
    if section["key"] == "auto_mua_nhieu":
        section["groups"][0]["fields"].append(f("target_npc_id","ID NPC shop (trống = tự xác định)","nullable_number",minimum=0,maximum=32767,help="Chọn vật phẩm từ shop sẽ điền NPC và map. Cấu hình cũ hỗ trợ 1581 → NPC 56, 1337 → NPC 92."))
(ROOT/"frontend"/"schema.json").write_text(json.dumps(schema,ensure_ascii=False,indent=2),encoding="utf-8")
print("Generated web settings schema")
