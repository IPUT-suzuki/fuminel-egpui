# Whiteboard

Fuminel 用の部品。EasyUI に同じものはない。位置と内容、接続は呼び出し元が持ち、カメラと選択は `Whiteboard` が持つ。

`BoardTool` で選択、手のひら、ノート、テキスト、図形、接続を切り替える。背景のドラッグは範囲選択。ホイールと Space 押下中のドラッグで移動し、Ctrl とホイールでポインターを中心に拡大・縮小する。移動中の位置は仮に描き、離したときに選択全体を一つの `BoardEvent::Move` で伝える。

`BoardCard` の大きさはボード上の単位で指定する。`BoardEditor` には `PageEditor` または `TextInput` を渡す。共有するページを `document` に渡すと拡大縮小に合わせて本文と余白を調整する。

`documents` はノートごとの `PageEditor` を受け取る。ノートを1枚選び、`toggle_slice` または K・- で分割線を出す。切る場所を押すと、`BoardEvent::Slice` でノート番号、切った後の先頭ブロック、上端からの距離を渡す。
