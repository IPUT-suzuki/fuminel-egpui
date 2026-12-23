# EGPUI

[EasyUI](https://easyui.site) の部品 144 個を、[GPUI](https://www.gpui.rs/) で作り直した Rust の crate です。色・角丸・variant・size・アニメーションは EasyUI と同じです。

この公開リポジトリは [4rtofl/EGPUI](https://github.com/4rtofl/EGPUI) から派生した独立版です。ライセンスは引き続き MPL-2.0 です。

## Web カタログを開く

Rust と Python 3 を用意し、リポジトリのルートで実行します。初回のみターゲットと `web/Cargo.lock` に合わせた CLI を入れてください。

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
./web/build.sh
python3 -m http.server 4191 --bind 127.0.0.1 --directory web/target/site
```

Chrome で [Button のプレビュー](http://127.0.0.1:4191/#button) を開きます。部品を検索し、実際に操作したり「使用例」から Rust コードをコピーしたりできます。テーマとお気に入りはブラウザに保存されます。

Web 版もデスクトップ版と同じ [デモ一覧と実装](examples/gallery/pages) を使います。変更後は `./web/build.sh` で再生成してください。配信時は `web/target/site` 内のライセンスファイルも含め、Wasm を `application/wasm` で配信します。

- 描画には WebGPU または WebGL 2 が必要です。初回は約 42 MiB の Wasm を読み込みます。
- 外部画像は接続先の CORS 設定により表示できない場合があります。日本語には [Noto Sans CJK JP](LICENSE-NOTO) のサブセットを使います。ひらがな、カタカナ、JIS X 0208 の漢字に対応しています。範囲外の人名用漢字や異体字は表示できない場合があります。欧文の代替フォントには [DejaVu Sans](LICENSE-DEJAVU) を使います。

## デスクトップ版を開く

```sh
cargo run --example gallery                     # すべての部品を見る
cargo run --example gallery -- smooth-accordion # 1 つの部品から開く
```

## 入れる

```toml
[dependencies]
egpui = "0.3"
gpui = "0.3.0" # EGPUI と同じ版にする
# アプリを起動する crate。font-kit は macOS で文字を描き、wayland と x11 は Linux の窓を開きます
gpui_platform = { version = "0.3.0", features = ["font-kit", "wayland", "x11"] }
```

## 使う

```rust
use egpui::{ActiveTheme, Button, ButtonVariant};
use gpui::{App, Context, FocusHandle, Window, WindowOptions, div, prelude::*, relative};

struct Hello {
    focus: FocusHandle,
}

impl Render for Hello {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let root = div()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text_primary)
            .font_family(theme.font_sans.clone())
            .line_height(relative(1.5));
        // Tab と Shift+Tab で部品の間のフォーカスを移す
        egpui::focus::root(root, &self.focus, cx).child(
            Button::new("save")
                .label("保存する")
                .variant(ButtonVariant::Secondary)
                .on_click(|_, _, _| println!("saved")),
        )
    }
}

fn main() {
    // Lucide のアイコンを GPUI に渡す
    gpui_platform::application().with_assets(egpui::Assets).run(|cx: &mut App| {
        egpui::init(cx); // Geist と JetBrains Mono を入れる
        cx.open_window(WindowOptions::default(), |window, cx| {
            cx.new(|cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                Hello { focus }
            })
        })
        .detach_and_log_err(cx);
    });
}
```

- 色は既定で EasyUI の暗い表示です。明るい表示にするときは `cx.set_global(egpui::Theme::light())` を呼びます
- 部品を入れる要素には幅を決めます（`.w_full()` など）。幅が決まっていないと、`max_w` の付いた部品の文が切れたり重なったりします
- EasyUI と違うところは、各モジュールの doc の「EasyUI との違い」にあります

## 部品

部品ごとに、同じ名前のモジュールがあります。主な型は crate の直下にもあります（`egpui::SmoothAccordion`）。gallery のページの名前は、easyui.site の URL の最後の部分と同じです。

<details>
<summary>部品の一覧（144 個）</summary>

<!-- components:start -->
| EasyUI の部品 | モジュール |
|---|---|
| [Activity Feed](https://easyui.site/components/activity-feed) | `egpui::activity_feed` |
| [Activity Heatmap](https://easyui.site/components/activity-heatmap) | `egpui::activity_heatmap` |
| [Advanced Data Table](https://easyui.site/components/advanced-data-table) | `egpui::advanced_data_table` |
| [AI Agent Activity](https://easyui.site/components/ai-agent-activity) | `egpui::ai_agent_activity` |
| [AI Image Reveal](https://easyui.site/components/ai-image-reveal) | `egpui::ai_image_reveal` |
| [AI Response](https://easyui.site/components/ai-response) | `egpui::ai_response` |
| [Airport Matrix Clock](https://easyui.site/components/airport-matrix-clock) | `egpui::airport_matrix_clock` |
| [Alert](https://easyui.site/components/alert) | `egpui::alert` |
| [Animated File Upload](https://easyui.site/components/animated-file-upload) | `egpui::animated_file_upload` |
| [Animated Number Morph](https://easyui.site/components/animated-number) | `egpui::animated_number` |
| [Animated Tabs](https://easyui.site/components/animated-tabs) | `egpui::animated_tabs` |
| [Avatar Stack](https://easyui.site/components/avatar-stack) | `egpui::avatar_stack` |
| [Badge](https://easyui.site/components/badge) | `egpui::badge` |
| [Bar Chart](https://easyui.site/components/bar-chart) | `egpui::bar_chart` |
| [Batch Gesture Tray](https://easyui.site/components/batch-gesture-tray) | `egpui::batch_gesture_tray` |
| [Book Call Button](https://easyui.site/components/book-call-button) | `egpui::book_call_button` |
| [Bookshelf](https://easyui.site/components/bookshelf) | `egpui::bookshelf` |
| [Branching Submenu](https://easyui.site/components/branching-submenu) | `egpui::branching_submenu` |
| [Breadcrumb](https://easyui.site/components/breadcrumb) | `egpui::breadcrumb` |
| [Butterfly](https://easyui.site/components/butterfly) | `egpui::butterfly` |
| [Button](https://easyui.site/components/button) | `egpui::button` |
| [Calendar](https://easyui.site/components/calendar) | `egpui::calendar` |
| [Candlestick Chart](https://easyui.site/components/candlestick-chart) | `egpui::candlestick_chart` |
| [Car Smoke Page Transition](https://easyui.site/components/car-smoke-page-transition) | `egpui::car_smoke_page_transition` |
| [Chat](https://easyui.site/components/chat) | `egpui::chat` |
| [Circular Orbit](https://easyui.site/components/circular-orbit) | `egpui::circular_orbit` |
| [Code Snippet Deck](https://easyui.site/components/code-snippet-deck) | `egpui::code_snippet_deck` |
| [Combobox](https://easyui.site/components/combobox) | `egpui::combobox` |
| [Command Menu](https://easyui.site/components/command-menu) | `egpui::command_menu` |
| [Cursor Follower](https://easyui.site/components/cursor-follower) | `egpui::cursor_follower` |
| [Data Table](https://easyui.site/components/data-table) | `egpui::data_table` |
| [Date Picker](https://easyui.site/components/date-picker) | `egpui::date_picker` |
| [Density Lens](https://easyui.site/components/density-lens) | `egpui::density_lens` |
| [Dependency Trace](https://easyui.site/components/dependency-trace) | `egpui::dependency_trace` |
| [Depth Corridor](https://easyui.site/components/depth-corridor) | `egpui::depth_corridor` |
| [DirectionalTooltip](https://easyui.site/components/directional-tooltip) | `egpui::directional_tooltip` |
| [Donut Chart](https://easyui.site/components/donut-chart) | `egpui::donut_chart` |
| [Dot Field](https://easyui.site/components/dot-field) | `egpui::dot_field` |
| [Dot Shader](https://easyui.site/components/dot-shader) | `egpui::dot_shader` |
| [Drag to Confirm](https://easyui.site/components/drag-to-confirm) | `egpui::drag_to_confirm` |
| [DrawCheckbox](https://easyui.site/components/draw-checkbox) | `egpui::draw_checkbox` |
| [Dynamic Island](https://easyui.site/components/dynamic-island) | `egpui::dynamic_island` |
| [Earnings](https://easyui.site/components/earnings) | `egpui::earnings` |
| [Evil Eye](https://easyui.site/components/evil-eye) | `egpui::evil_eye` |
| [Expandable Data Row](https://easyui.site/components/expandable-data-row) | `egpui::expandable_data_row` |
| [Expandable Search](https://easyui.site/components/expandable-search) | `egpui::expandable_search` |
| [FAQ](https://easyui.site/components/faq) | `egpui::faq` |
| [Floating Action Dock](https://easyui.site/components/floating-action-dock) | `egpui::floating_action_dock` |
| [Focus Mode](https://easyui.site/components/focus-mode) | `egpui::focus_mode` |
| [Form](https://easyui.site/components/form) | `egpui::form` |
| [Funnel Chart](https://easyui.site/components/funnel-chart) | `egpui::funnel_chart` |
| [Glass Navbar](https://easyui.site/components/glass-navbar) | `egpui::glass_navbar` |
| [Glitch Text](https://easyui.site/components/glitch-text) | `egpui::glitch_text` |
| [Glyph Matrix](https://easyui.site/components/glyph-matrix) | `egpui::glyph_matrix` |
| [Gooey Menu](https://easyui.site/components/gooey-menu) | `egpui::gooey_menu` |
| [Gravity Particle Burst](https://easyui.site/components/gravity-particle-burst) | `egpui::gravity_particle_burst` |
| [Hamburger Menu](https://easyui.site/components/hamburger-menu) | `egpui::hamburger_menu` |
| [Interactive Area Chart](https://easyui.site/components/interactive-area-chart) | `egpui::interactive_area_chart` |
| [Interactive Timeline](https://easyui.site/components/interactive-timeline) | `egpui::interactive_timeline` |
| [Intro Loader](https://easyui.site/components/intro-loader) | `egpui::intro_loader` |
| [iOS-style Search Bar](https://easyui.site/components/ios-search-bar) | `egpui::ios_search_bar` |
| [Liquid Ripple Button](https://easyui.site/components/liquid-ripple-button) | `egpui::liquid_ripple_button` |
| [Liquid Toggle](https://easyui.site/components/liquid-toggle) | `egpui::liquid_toggle` |
| [Live Line Chart](https://easyui.site/components/live-line-chart) | `egpui::live_line_chart` |
| [Loader](https://easyui.site/components/loader) | `egpui::loader` |
| [LockInput](https://easyui.site/components/lock-input) | `egpui::lock_input` |
| [Login](https://easyui.site/components/login) | `egpui::login` |
| [macOS Folder Cards](https://easyui.site/components/mac-os-folder-cards) | `egpui::mac_os_folder_cards` |
| [Magnetic Button](https://easyui.site/components/magnetic-button) | `egpui::magnetic_button` |
| [Meteors](https://easyui.site/components/meteors) | `egpui::meteors` |
| [Metric HUD](https://easyui.site/components/metric-hud) | `egpui::metric_hud` |
| [Model Picker](https://easyui.site/components/model-picker) | `egpui::model_picker` |
| [Money Card](https://easyui.site/components/money-card) | `egpui::money_card` |
| [Morphing Blob](https://easyui.site/components/morphing-blob) | `egpui::morphing_blob` |
| [Morphing Button](https://easyui.site/components/morphing-button) | `egpui::morphing_button` |
| [Morphing Dialog](https://easyui.site/components/morphing-dialog) | `egpui::morphing_dialog` |
| [Morphing Icon](https://easyui.site/components/morphing-icon) | `egpui::morphing_icon` |
| [Morphing Mega Menu](https://easyui.site/components/morphing-mega-menu) | `egpui::morphing_mega_menu` |
| [Morphing Shape Loader](https://easyui.site/components/morphing-shape-loader) | `egpui::morphing_shape_loader` |
| [Neon Edge Button](https://easyui.site/components/neon-edge-button) | `egpui::neon_edge_button` |
| [Nimbu Mirchi](https://easyui.site/components/nimbu-mirchi) | `egpui::nimbu_mirchi` |
| [Not Found](https://easyui.site/components/not-found) | `egpui::not_found` |
| [Notification Bell](https://easyui.site/components/notification-bell) | `egpui::notification_bell` |
| [Notification Stack](https://easyui.site/components/notification-stack) | `egpui::notification_stack` |
| [Orbital Loading Ring](https://easyui.site/components/orbital-loading-ring) | `egpui::orbital_loading_ring` |
| [OriginDropdown](https://easyui.site/components/origin-dropdown) | `egpui::origin_dropdown` |
| [OTP Card](https://easyui.site/components/otp-card) | `egpui::otp_card` |
| [OTP Input](https://easyui.site/components/otp-input) | `egpui::otp_input` |
| [Package Box](https://easyui.site/components/package-box) | `egpui::package_box` |
| [Particle Delete](https://easyui.site/components/particle-delete) | `egpui::particle_delete` |
| [Payment Receipt Printer](https://easyui.site/components/payment-receipt-printer) | `egpui::payment_receipt_printer` |
| [Payment Status](https://easyui.site/components/payment-status) | `egpui::payment_status` |
| [Peek Card](https://easyui.site/components/peek-card) | `egpui::peek_card` |
| [Photo Box](https://easyui.site/components/photo-box) | `egpui::photo_box` |
| [Pill Navigation](https://easyui.site/components/pill-navigation) | `egpui::pill_navigation` |
| [PressButton](https://easyui.site/components/press-button) | `egpui::press_button` |
| [Pricing](https://easyui.site/components/pricing) | `egpui::pricing` |
| [Product Tour](https://easyui.site/components/product-tour) | `egpui::product_tour` |
| [Profile Card](https://easyui.site/components/profile-card) | `egpui::profile_card` |
| [Prompt Input](https://easyui.site/components/prompt-input) | `egpui::prompt_input` |
| [Pull to Refresh](https://easyui.site/components/pull-to-refresh) | `egpui::pull_to_refresh` |
| [Rainbow Button](https://easyui.site/components/rainbow-button) | `egpui::rainbow_button` |
| [Recovery Ledger](https://easyui.site/components/recovery-ledger) | `egpui::recovery_ledger` |
| [Reveal Card](https://easyui.site/components/reveal-card) | `egpui::reveal_card` |
| [Rocket Party Popper](https://easyui.site/components/rocket-party-popper) | `egpui::rocket_party_popper` |
| [Schedule Planner](https://easyui.site/components/schedule-planner) | `egpui::schedule_planner` |
| [Scroll Progress Navigation](https://easyui.site/components/scroll-progress-nav) | `egpui::scroll_progress_nav` |
| [Scroll Velocity Text](https://easyui.site/components/scrollvelocitytext) | `egpui::scrollvelocitytext` |
| [Selection Basket](https://easyui.site/components/selection-basket) | `egpui::selection_basket` |
| [SettleModal](https://easyui.site/components/settle-modal) | `egpui::settle_modal` |
| [Sheet](https://easyui.site/components/sheet) | `egpui::sheet` |
| [Shooting Stars](https://easyui.site/components/shooting-stars) | `egpui::shooting_stars` |
| [Sidebar](https://easyui.site/components/sidebar) | `egpui::sidebar` |
| [Sign Up](https://easyui.site/components/sign-up) | `egpui::sign_up` |
| [Skeleton](https://easyui.site/components/skeleton) | `egpui::skeleton` |
| [SlidePagination](https://easyui.site/components/slide-pagination) | `egpui::slide_pagination` |
| [Small Floating Dock](https://easyui.site/components/small-floating-dock) | `egpui::small_floating_dock` |
| [Smart Comparison](https://easyui.site/components/smart-comparison) | `egpui::smart_comparison` |
| [Smooth Accordion](https://easyui.site/components/smooth-accordion) | `egpui::smooth_accordion` |
| [Sparkles Core](https://easyui.site/components/sparkles-core) | `egpui::sparkles_core` |
| [Speed Warp](https://easyui.site/components/speed-warp) | `egpui::speed_warp` |
| [Split Button](https://easyui.site/components/split-button) | `egpui::split_button` |
| [Spotlight Card](https://easyui.site/components/spotlight-card) | `egpui::spotlight_card` |
| [Spotlight Search](https://easyui.site/components/spotlight-search) | `egpui::spotlight_search` |
| [SpringSelect](https://easyui.site/components/spring-select) | `egpui::spring_select` |
| [Stack Unfold Panel](https://easyui.site/components/stack-unfold-panel) | `egpui::stack_unfold_panel` |
| [Stacked Cards](https://easyui.site/components/stacked-cards) | `egpui::stacked_cards` |
| [Stat Card](https://easyui.site/components/stat-card) | `egpui::stat_card` |
| [Stepper](https://easyui.site/components/stepper) | `egpui::stepper` |
| [Sticky Pages](https://easyui.site/components/sticky-pages) | `egpui::sticky_pages` |
| [Story Cards](https://easyui.site/components/story-card) | `egpui::story_card` |
| [StretchSwitch](https://easyui.site/components/stretch-switch) | `egpui::stretch_switch` |
| [Text Scramble Decoder](https://easyui.site/components/text-scramble-decoder) | `egpui::text_scramble_decoder` |
| [Thinking Orb](https://easyui.site/components/thinking-orb) | `egpui::thinking_orb` |
| [Torque Dial](https://easyui.site/components/torque-dial) | `egpui::torque_dial` |
| [Traffic Card](https://easyui.site/components/traffic-card) | `egpui::traffic_card` |
| [Typewriter Button](https://easyui.site/components/typewriter-button) | `egpui::typewriter_button` |
| [Undo Toast](https://easyui.site/components/undo-toast) | `egpui::undo_toast` |
| [UnfoldAccordion](https://easyui.site/components/unfold-accordion) | `egpui::unfold_accordion` |
| [VelocityToast](https://easyui.site/components/velocity-toast) | `egpui::velocity_toast` |
| [Wallet Balance](https://easyui.site/components/wallet-balance) | `egpui::wallet_balance` |
| [Wallet Card](https://easyui.site/components/wallet-card) | `egpui::wallet_card` |
| [Wave Slider](https://easyui.site/components/wave-slider) | `egpui::wave_slider` |
| [Wave Transition](https://easyui.site/components/wave-transition) | `egpui::wave_transition` |
<!-- components:end -->

</details>

## 版

- 0.3.0: `ai_response::AIResponseActions` が中身の無い構造体から欄を持つ構造体に変わりました。`AIResponseActions` だけを値として書いていた使い方は動かなくなります。`AIResponseActions::new()` に変えてください。

## 開発

build に要るもの・確かめるコマンド・版の出し方は [CONTRIBUTING.md](CONTRIBUTING.md) にあります。

## ライセンス

[MPL-2.0](LICENSE) です。部品の形は EasyUI（MIT、© 2026 Suraj Maurya）から取っています。EasyUI のライセンス文は [LICENSE-EASYUI](LICENSE-EASYUI) にあります。
