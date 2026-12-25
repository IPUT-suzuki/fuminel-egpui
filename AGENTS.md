# エージェントへの決まり（EGPUI）

EGPUI で作業するエージェント（Claude Code・Codex など）が守ることです。`CLAUDE.md` は、このファイルを読み込むだけです。

## 何を作るか

[EasyUI](https://easyui.site) の部品を、GPUI 0.3.0（crates.io の `gpui`。gallery の窓は `gpui_platform` で開きます）で作り直します。元のソースは、EasyUI の commit `bffca39` を clone した `/Users/totosuki/Project/EGPUI-easyui-source` にあります。そこは読むだけにし、コマンドを実行しません。

| 読むもの | 場所 |
|---|---|
| 部品のソース | `src/components/ui/<Name>.tsx`（部品ごとのファイルは `registry.json` の `files`） |
| props・特徴・説明 | `src/components/registry/details/<slug>.ts` |
| easyui.site の部品のページで動く見本 | `src/components/docs/detail/demos/items/<slug>.demo.tsx`。中身が `INLINE_DEMO_COMPONENTS` を返すだけなら、`docs/detail/inline-demo-registry.tsx` が指す `docs/detail/demos/<slug>.demo.tsx` |
| 部品の一覧に出す小さな絵 | `src/components/registry/previews/items/<slug>.tsx`（部品を使わない模型が多いので、gallery の見本にしない） |
| 共通の部品 | `src/lib/`（`chart-primitives.tsx`・`AccessibleDialog.tsx`・`dashboard-chart-utils.ts`・`motion-tokens.ts`） |
| 色と角丸 | `src/styles/tokens.css` と `src/styles/index.css` の `@theme`（EGPUI の `Theme` に移してある） |

元のコードの値（props と既定値・variant・size・状態・色・余白・角丸・影・アニメーションの spring と時間と遅延）を、そのまま写します。見た目は easyui.site の暗い表示（`.dark`）を正にし、明るい表示も `Theme::light()` で切り替わるようにします。

## 置き場所と名前

- 部品 1 つにモジュール 1 つ: `src/<slug を snake_case にした名前>.rs`（`smooth-accordion` なら `src/smooth_accordion.rs`）。1 ファイルに収まらなければ `src/<名前>/mod.rs` と下のファイルにします
- `src/lib.rs` の部品の節に `pub mod <名前>;` を英字順の位置に足し、主な型を下の `pub use` の節に足します
- 自分の群の部品だけが使う共通の部分（グラフの軸、ダイアログの土台など）は、群の中のモジュールに置きます（`src/chart.rs` など）。先に、既にある `motion`・`icon`・`theme`・`tailwind` で済まないかを見ます
- gallery: `examples/gallery/pages/<名前>.rs` に `pub fn build(window: &mut Window, cx: &mut App) -> AnyView` を書き、`examples/gallery/pages/mod.rs` に `mod` の行と `PAGES` の項目を英字順の位置に足します。中身は easyui.site の部品のページで動く見本（`demos/items/<slug>.demo.tsx`）と同じにします
- `cargo run --example gallery -- <slug>` で、その部品のページから開きます

## API の形

- `Name::new(id)` と、React の props を snake_case にした builder のメソッド。既定値は React の既定と同じにします
- 選択肢（variant・tone・size）は `#[non_exhaustive]` の enum にします
- コールバックは `on_<名前>(impl Fn(&<渡すもの>, &mut Window, &mut App) + 'static)` にします
- children（ReactNode）は `impl IntoElement` で受け、`AnyElement` で持ちます
- 親が持つ状態（開いているか、選んでいる値）は props で受けます。部品の中だけの状態（hover、閉じる途中）は、`window.use_keyed_state` に部品の id から作った key で持ちます。フォーカスや文字入力が要る部品は `Entity`（`Render`）にします
- 色は `cx.theme()` から取ります。Tailwind の名前の付いた色（`rose-500`）は `egpui::tailwind::ROSE_500` です。`dark:` は `theme.is_dark()` で分けます。`bg-[var(--surface)]`・`bg-surface` は `theme.surface` です（EasyUI の `tailwind.config.js` は使われていないので、`bg-surface` などは easyui.site では色が付いていません。元の意図どおり Theme の色にします）
- 角丸は `Theme` の `rounded*()` です。EasyUI では `rounded` 4px、`rounded-sm` 8.4px、`rounded-md` 11.2px、`rounded-lg` 14px、`rounded-xl` 19.6px、`rounded-2xl` 25.2px です（2026-12-13 に easyui.site で測った値。Tailwind の既定と違います）。`rounded-[10px]` などの値は、その px のままにします
- 書体は `theme.font_sans`（Geist）と `theme.font_mono`（JetBrains Mono）です。gallery の一番外側で `font_sans` を指定してあります
- アイコンは `Icon::new(IconName::…)` です。lucide-react の名前と `IconName` の対応は `src/icon_names.rs` の doc にあります（`Loader2` は `LoaderCircle`）。GPUI の svg は親の文字の色を使わないので、`.color()` を必ず指定します。`strokeWidth` は `.stroke_width()` です
- アニメーションは `egpui::motion` です
  - 状態が変わったら動く値（framer-motion の `animate`）: `motion::animate(window, cx, key, target, Spring::SNAPPY)`。`initial` があれば `motion::animate_from`
  - `AnimatePresence`: `motion::presence`
  - 繰り返す動き・最初に出るときだけの動き: GPUI の `with_animation(id, Spring::…​.animation() か Tween::new(…).animation(), |element, delta| …)`。`repeat: Infinity` は `.repeat()`
  - `motion-tokens.ts` の名前は `Spring::GENTLE`・`Tween::EASE_SOFT` などです。transition の値（stiffness・damping・mass・duration・ease・delay）は元のままにします
  - 値の補間は `motion::lerp`、色は `motion::mix` です

## GPUI 0.3.0 に無いものと、代わりのやり方

| CSS・ブラウザの機能 | 代わり |
|---|---|
| div の `transform`（translate・scale・rotate） | translate は `relative()`・`absolute()` の `left`・`top` か margin を動かす。scale は中心を保って幅・高さ（と文字の大きさ）を動かすか、opacity にする。rotate は `Icon::rotate`（svg だけ）か、`canvas` で回した点を描く |
| `filter: blur`・`backdrop-filter` | 光りは `theme::gaussian_shadow`（`filter: blur(r)` の r をそのまま渡す）。すりガラスは半透明の背景 |
| `box-shadow`・`shadow-*` | `theme::shadow(x, y, blur, spread, color)` に CSS の数をそのまま渡す（GPUI の `blur_radius` は標準偏差で、CSS は blur の半分を標準偏差にするので、半分にして渡している）。Tailwind の `shadow-*` は `.tw_shadow_*()`。GPUI の `.shadow_*()` と、CSS の数を入れた `BoxShadow { .. }` は 2 倍ぼけるので使わない。GPUI の影は要素の内側も塗るので、`ring-*` は `focus::outline` で描く。`inset` の影は `BoxShadow` の `inset: true` で描ける |
| `outline`・`ring-*`・`focus-visible:*` | `focus::outline`・`focus_visible`・`focus_ring`。GPUI は absolute の子を枠の内側から置くので、枠（border）のある箱では `focus::outline_with_border` |
| `position: absolute`（`top`・`left` 無し） | GPUI の div は、`.flex()` が無いと子を block で縦に並べ、`top`・`left` の無い absolute の子は前の子の後ろに置く。また、inset の無い absolute の子は親の padding の内側に置かれる（`.absolute().size_full()` は padding の分ずれてはみ出す）。`top_0()`・`left_0()`・`inset_0()` などを付ける |
| flex の行の中の文（`min-w-0` の無いもの） | GPUI の文は、min-content の幅を測られると折り返さない 1 行の幅を返すので、縮まずにはみ出し、隣の要素が押しつぶされる。文の要素に `min_w_0()`、隣の点や icon に `flex_none()` を付ける |
| 枠（border）に重なる子（数の印など） | GPUI は枠を子の後に描くので、子が枠の線に横切られる。枠の外の兄弟にして重ねる |
| `overflow-hidden` と `rounded-*` で角を切る | GPUI の `overflow_hidden()` は四角に切り、角の丸みでは切らない。はみ出す子の角も同じ丸みにするか、子を内側に収める |
| `opacity` を掛けた色 | `Hsla::opacity(f)` は今の alpha に `f` を掛ける。`c.opacity(c.a * t)` と書くと alpha が 2 回掛かるので、`c.opacity(t)` と書く |
| 高さの決まらない grid の `grid-rows-*`（`minmax(0, 1fr)`） | GPUI の `grid_rows(n)` の行は、grid の高さが決まらないと 0 になり、中身が重なる。行を flex の列にするか、grid に高さを決める |
| `grid-cols-*`（`minmax(0, 1fr)`）の列の比 | basis 0 の flex で写すと、各列の左右の余白が basis に足されて比がずれる。セルを余白の無い列の箱に入れ、余白はその中に付ける |
| framer-motion の spring で動かす値 | `motion::WithMotion::with_motion(id, spring, animator)` で動かし、ばねの値は animator の中で受け取る（GPUI 0.3.0 の `with_animation` は、easing の値が 0〜1 を出ても動く） |
| 半透明のパスを重ねて描く光やグラデーション | GPUI 0.2.2 はパスを 8 bit の中間の texture に描いたので、重ねると色相がずれ、今の部品は各画素を 1 回だけ塗っている（内の円を抜いた輪を並べる）。0.3.0 はパスを直接描く。元と同じように重ねて描くときは、色を画像で確かめる |
| `max-w-*` の中で折り返す行や文 | taffy 0.9 は、幅の決まっていない flex の要素の子を `max_w` で狭める前の幅で並べ、その高さを使い続ける。外側の要素に幅を決めるか、`max_w` を block の div に付けて中の flex を `w_full` にする |
| 3 色以上のグラデーション・radial | `gpui::linear_gradient` は 2 色なので、重ねた div か `canvas` で描く |
| `<canvas>` の 2D・WebGL | `gpui::canvas` の paint で `window.paint_quad`・`window.paint_path`（`gpui::PathBuilder`）を使い、`window.request_animation_frame()` で毎フレーム描く |
| `letter-spacing`・`mix-blend-mode`・`clip-path`・`mask` | 無い。近い見た目にする |
| パスの線の端と角（`stroke-linecap`・`stroke-linejoin`） | `PathBuilder` の `PathStyle::Stroke(StrokeOptions { line_cap, line_join, .. })`。`LineCap`・`LineJoin` は `gpui` にある |
| `role`・`aria-*`・読み上げ | `div` の `role()`・`aria_label()` など（`accesskit`）。今の部品は付けていない |
| `-webkit-font-smoothing: antialiased`（文字を太らせない） | 無い。GPUI 0.3.0 は macOS で、文字の色が明るいほど線を太く描く。部品ごとには切れず、アプリ全体の `AppleFontSmoothing` を 0 にすると切れる。そのままだと、EasyUI の `antialiased` より太くなる |
| 字の縦の位置（1px より細かい指定） | GPUI 0.3.0 は、字の縦の位置を 1px 単位に丸めて描く（0.2.2 は macOS で 1/4px 単位）。字が最大 1px（0.5pt）下がることがある |
| スクロール量・クリップボード | `ScrollHandle`・`cx.write_to_clipboard` |

代えたところは、部品のモジュールの doc の最後に「EasyUI との違い」の節を作り、何を何で代えたかを箇条書きにします。

## 文字入力

文字入力の部品（`text_input` の `TextInput`）は、群 `inputs` のセッションが作ります。ほかの群は、文字入力の要る部品を受け持ちません。

`TextInput` を枠で囲むときは、いちばん外の枠に `InputFrame::input_frame` を付けます。枠の中のアイコンや余白を押しても、書けるようになります。`on_mouse_down` で焦点を移すだけだと、外側の焦点を取る枠に奪われます。

## 確かめる

この Mac には Xcode が無いので、`--features gpui_platform/runtime_shaders` を付けます（CI の macOS では付けずに通ります）。

```sh
cargo fmt --all
cargo clippy --all-targets --locked --features gpui_platform/runtime_shaders -- -D warnings
cargo test --locked --features gpui_platform/runtime_shaders
cargo build --example gallery --features gpui_platform/runtime_shaders
```

- 作った部品ごとに、`./target/debug/examples/gallery <slug>` を裏で 5 秒動かし、落ちずに動き続けることと、ログに panic が無いことを確かめます
- 見た目は、`EGPUI_THEME=dark EGPUI_SHOT=<画像>.png ./target/debug/examples/gallery <slug>` で窓の画像を書き出して確かめます（`examples/gallery/shot.rs`。画面収録の許可は要りません）。`EGPUI_SHOT` だけ・`EGPUI_SCRIPT` だけ（`shot` の手順が無いもの）のときは、窓を前に出さず、キーボードの入力も取らずに、ほかの窓の後ろに開くので、撮っている間もこの Mac で作業できます。後ろの窓は macOS が描いた画像を更新しないことがあるので、押してから撮るとき（`EGPUI_SCRIPT` に `shot` がある、または両方を付けた）は前に出します。画像は 2 倍の大きさで、sRGB です。runtime_shaders の build は起動直後のフレームが遅いので、待つ時間（`EGPUI_SHOT_DELAY_MS`）は既定で 4000 です
- 押したあとの動きの途中は、`EGPUI_SCRIPT` で決まった時刻に押して写します。例: `EGPUI_SCRIPT="wait 3000; click 486 194; wait 120; shot a.png; key tab; wait 400; shot b.png"`。手順は `wait <ms>`・`at <ms>`（手順を始めてから `ms` まで待つ。`shot` は 50ms 以上かかり、その後の `wait` はその分遅れるので、時刻をそろえて何枚も写すときは `at` を使う）・`move`・`down`・`up`・`click <x> <y>`（動かして 50ms 待ち、押して 80ms 待って離す）・`key <キー>`（`tab`・`enter`・`shift-tab` など）・`shot <画像>`（窓の一部が透けて写ったら 10 回まで撮り直す。写るのは、書いた時刻より 50〜75ms 後の形。PNG は別のスレッドで書く）で、座標は窓の中身の左上からの pt（画像の px の半分）です。押したあとの形が写るまでに 100ms ほどかかることがあり、動きの途中（押してから 100〜200ms）の画像は回ごとに違います（ほかの群の build で load average が 5〜7 のとき）。止まった形は 300ms 以上待って比べ、途中の形は何回か写して比べます。起動ごとに、押してから写すまでの時刻が数十〜100ms ずれ、`shot` の間の 36〜40ms はフレームを描かないので、動きの曲線を比べるときは、部品の値と時刻を一時的にログへ書き、見本の `requestAnimationFrame` で読んだ値と並べる方が確かです（見本は click から次のフレームまで 10〜17ms 遅れて動き始めます）
- GPUI は画面の display link が動く間だけ窓を描き、display link が描いたフレームは画像に写らないことがあります（画面が眠っているときなど）。そこで gallery は、GPUI が画面の 1 フレーム（この Mac では 1/120 秒）の間に描かなかったときに自分でフレームを描き、写す直前にもう一度描きます（`EGPUI_SHOT`・`EGPUI_SCRIPT` のどちらも）
- 元のコードが `requestAnimationFrame` のたびに 1 歩進めるもの（canvas の部品など）は、GPUI でも描くたびに 1 歩進めます。この Mac の Chrome は 1 秒に約 120 回描くので、見本もその速さで動きます
- 元のコードから見た目や動きが読み取れないときは、Chrome（Claude in Chrome）で `https://easyui.site/components/<slug>` を開いて確かめてかまいません。開いたタブは閉じます
- テストは、壊れても気付けない計算（座標・補間・並べ方）にだけ書きます

## commit

- 部品ごとに commit します。題は「<EasyUI の名前> を作る」のような「〜する」で終わる日本語の文、本文は 1〜2 行です。末尾に `Co-Authored-By: Claude …` の trailer を付けます
- push しません。PR を作りません
- ほかの群の部品のファイルを変えません。共通のファイル（`src/lib.rs`・`examples/gallery/pages/mod.rs`）には、自分の行を足すだけにします
- 共通の部分（`motion`・`icon`・`icon_names`・`theme`・`tailwind`・`assets`・`button`・gallery の `main.rs`）を直したいときは、直さずに、群の報告に書きます。統合する側が直します
- 群の報告は `docs/porting/<群の名前>.md` に書いて commit します。部品ごとに、作った型の名前と、「EasyUI との違い」を書きます
