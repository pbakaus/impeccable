import SwiftUI
Text("Live").font(.system(size: 14)) // expect: ios-fixed-font-size
Text("Live").font(.system(size: 15)) // expect: ios-fixed-font-size
let output = ImageRenderer(content: Text("Export").font(.system(size: 9)))
struct ExportCard: View { var body: some View { Text("Export").font(.system(size: 9)) } }
let image = ImageRenderer(content: ExportCard())
let rasterContent = Text("Export").font(.system(size: 8))
let renderer = ImageRenderer(content: rasterContent)
let graphic = UIGraphicsImageRenderer(size: size).image { context in Text("Export").font(.system(size: 8)) }
let host = UIHostingController(rootView: Text("Export").font(.system(size: 8)))
host.view.drawHierarchy(in: bounds, afterScreenUpdates: true)
struct SharedCard: View { var body: some View { Text("Live").font(.system(size: 16)) } } // expect: ios-fixed-font-size
let sharedImage = ImageRenderer(content: SharedCard())
SharedCard()
let thumbnail = ImageRenderer(content: Text("Export").font(.system(size: 8))); Text("Live").font(.system(size: 18)) // expect: ios-fixed-font-size
