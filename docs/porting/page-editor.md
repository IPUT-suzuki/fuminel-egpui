# PageEditor

Fuminel 用の部品。EasyUI に同じものはない。`PageEditor::block_commands` では行左のボタンから段落を追加し、スラッシュに続けて文字を入力すると候補を絞り込める。見出しは6段階あり、記号を入力するとその場で変換する。`PageEditor::live_markdown` の従来の階層メニューは別の設定として残る。

タイトルの入力は呼び出し元の `TextInput` を `document_title` で受け取り、本文と一緒にスクロールする。`set_embedded` はボードでの編集用にタイトルと上下の余白を切り替える。

ボードでの分割位置は `PageEditor::split_points` が表示中の行から求める。折り返し、表の行、横並びの欄の途中には分割線を置かない。
