import SwiftUI
let size = 12
let scaled = UIFontMetrics(forTextStyle: .body).scaledValue(for: size)
Text("Body").font(.system(size: 14)) // expect: ios-fixed-font-size
Text("Body").font(.custom("Family", size: 15))
enum FirstMetrics { static let size = 12 }
enum OtherMetrics { static let size = 16 }
let firstScaled = UIFontMetrics.default.scaledValue(for: FirstMetrics.size)
Text("Body").font(.system(size: OtherMetrics.size)) // expect: ios-fixed-font-size
Text("Body").font(Font(UIFont.boldSystemFont(ofSize: 17))) // expect: ios-fixed-font-size
Text("Body").font(.system(size: size)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: scaled))
Text("Body").font(.system(size: FirstMetrics.size)) // expect: ios-fixed-font-size
let baseFont = UIFont.monospacedSystemFont(ofSize: 14, weight: .regular)
let scaledFont = UIFontMetrics.default.scaledFont(for: baseFont)
Text("Body").font(Font(scaledFont))
Text("Body").font(.body)
