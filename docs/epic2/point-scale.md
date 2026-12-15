# ミラーリング画像の入力座標

タップとスワイプの座標には、ミラーリングウィンドウ左上からのポイントを使う。ゲーム領域内の位置に切り出しのオフセットを足してから、ウィンドウの幅をキャプチャ画像の幅で割った倍率を横・縦の両方向に適用する。縦に余白があるキャプチャでも同じ倍率を使う。座標を整数に丸め、ウィンドウ外に出る点は送信前に拒否する。 [固定版 mirroir-mcp の座標変換](https://github.com/jfarcand/mirroir-mcp/blob/065777deb497f4f2b2da018e0cb7ebfc30a34d47/Sources/mirroir-mcp/ScreenshotGeometry.swift#L71-L82)

周回のタップ、演出中のタップ、一覧や戦利品のスワイプ、パネル操作は共通の変換を通る。各操作の画像照合と送信直前のウィンドウ確認を適用する。

`cargo test --locked --test mirror` で、1200×600ポイントのウィンドウに対する2400×1280ピクセルの合成キャプチャを検証する。ゲーム領域のずれを含むタップとスワイプの座標、ウィンドウ境界、送信直前に画像の高さが変わった場合の拒否を確認する。 [固定版 mirroir-mcp の縦長キャプチャのテスト](https://github.com/jfarcand/mirroir-mcp/blob/065777deb497f4f2b2da018e0cb7ebfc30a34d47/Tests/MCPServerTests/ScreenshotGeometryTests.swift#L259-L268)
