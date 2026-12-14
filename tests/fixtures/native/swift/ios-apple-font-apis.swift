import SwiftUI
Text("Body").font(.system(size: 14).weight(.bold)) // expect: ios-fixed-font-size
Text("Body").font(Font.custom("Family", size: 14).italic())
Text("Body").font(Font(UIFont.boldSystemFont(ofSize: 14))) // expect: ios-fixed-font-size
Text("Body").font(Font(UIFont.monospacedSystemFont(ofSize: 14, weight: .medium))) // expect: ios-fixed-font-size
Text("Body").font(size: 9, style: .body)
Text("Body").font(.dynamic(size: 9))
Text("Body").font(.scaled(size: 9))
Text("Body").font(Font.app(size: 9))
Text("Body").font(.system(size: compute(size: 9)))
let lineHeight = UIFont.systemFont(ofSize: 9).lineHeight
let family = UIFont(name: "Family", size: 9)?.familyName
let points = Font.system(size: 9).pointSize
let wrappedHeight = Font(UIFont.systemFont(ofSize: 9)).lineHeight
let measuringFont = UIFont.systemFont(ofSize: 9)
let measuredHeight = measuringFont.lineHeight
let measuringFamily = UIFont(name: "Family", size: 9)
let measuredFamily = measuringFamily?.familyName
Text("Body").font(.system(size: 9, style: .body))
Text("Body").font(Font.system(size: 9, scaling: .dynamic))
Text("Body").font(App.Font.system(size: 9))
Text("Body").font(.custom("Family", size: 9, scaling: .dynamic))
Text("Body").font(SwiftUI.Font.system(size: 14)) // expect: ios-fixed-font-size
Text("Body").font(SwiftUI.Font.custom("Family", size: 14))
Text("Body").font(Font(UIKit.UIFont.systemFont(ofSize: 14))) // expect: ios-fixed-font-size
Text("Body").font(Font(UIKit.UIFont.boldSystemFont(ofSize: 14))) // expect: ios-fixed-font-size
