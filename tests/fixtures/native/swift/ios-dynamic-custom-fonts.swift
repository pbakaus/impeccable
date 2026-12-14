import SwiftUI
Text("Title").font(.custom("TypeFace", fixedSize: 16)) // expect: ios-fixed-font-size
Text("Small").font(Font.custom("TypeFace", fixedSize: 8)) // expect: ios-fixed-font-size, ios-tiny-text
Text("Body").font(.system(size: 15)) // expect: ios-fixed-font-size
Text("Small").font(Font(UIFont.monospacedSystemFont(ofSize: 9, weight: .regular))) // expect: ios-fixed-font-size, ios-tiny-text
Text("Body").font(.custom("TypeFace", size: 8))
Text("Body").font(Font.custom("TypeFace", size: 9))
Text("Body").font(.custom("TypeFace", size: 10, relativeTo: .caption))
Text("Body").font(.custom("TypeFace", size: pointSize))
Image(systemName: "bell").font(.custom("TypeFace", fixedSize: 9))
Text("Small").font(.system(size: 8)) // expect: ios-fixed-font-size, ios-tiny-text
Text("Small").font(Font(UIFont.boldSystemFont(ofSize: 10))) // expect: ios-fixed-font-size, ios-tiny-text
