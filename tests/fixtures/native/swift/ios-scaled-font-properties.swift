import SwiftUI
Text("Body").font(.system(size: 14)) // expect: ios-fixed-font-size
Label("Body", systemImage: "star").font(.system(size: 15)) // expect: ios-fixed-font-size
Button("Body") {}.font(.system(size: 16)) // expect: ios-fixed-font-size
Text("Body").font(.custom("Family", size: 17))
Label("Symbol", systemImage: "star").labelStyle(.iconOnly).font(.system(size: 14))
Label("Symbol", systemImage: "star").font(.system(size: 14)).labelStyle(.iconOnly)
Image(systemName: "star").font(.system(size: 14))
Text("Body").font(.body)
Text("Body").font(.system(size: variable))
