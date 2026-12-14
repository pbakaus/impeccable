import SwiftUI
Text("Hi").font(.system(size: 8)) // expect: ios-tiny-text, ios-fixed-font-size
Text("Hi").font(.system(size: 9)) // expect: ios-tiny-text, ios-fixed-font-size
Text("Hi").font(.custom("Face", size: 10, relativeTo: .body))
Text("Hi").font(.system(size: 10.5)) // expect: ios-tiny-text, ios-fixed-font-size
Image("star").font(.system(size: 8))
Text("Hi").font(.system(size: 11)) // expect: ios-fixed-font-size
Text("Hi").font(.caption)
Text("Hi").font(.system(size: scaled))
Text("Hi").font(.system(size: 14)) // expect: ios-fixed-font-size
