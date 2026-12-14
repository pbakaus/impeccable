import SwiftUI
let baseSize = 14.0
let scaled = UIFontMetrics(forTextStyle: .body).scaledValue(for: baseSize)
Text("Body").font(.system(size: baseSize)) // expect: ios-fixed-font-size
let baseFont = UIFont.systemFont(ofSize: 16)
let scaledFont = UIFontMetrics.default.scaledFont(for: baseFont)
@ScaledMetric var captionSize = 13
Text("Body").font(.system(size: captionSize))
Text("Body").font(.system(size: scaled))
Image(systemName: "star").font(.system(size: 12))
Text("Body").font(.system(size: 17)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: 18)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: 19)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: 20)) // expect: ios-fixed-font-size
