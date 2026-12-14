import SwiftUI
Text("Tiny").font(.system(size: 9).weight(.bold)) // expect: ios-fixed-font-size, ios-tiny-text
Text("Tiny").font(.custom("Family", size: 9))
Text("Tiny").font(Font(UIFont.boldSystemFont(ofSize: 9))) // expect: ios-fixed-font-size, ios-tiny-text
Text("Tiny").font(Font(UIFont.monospacedSystemFont(ofSize: 9, weight: .regular))) // expect: ios-fixed-font-size, ios-tiny-text
Text("Body").font(size: 9)
Text("Body").font(.dynamic(size: 9))
Text("Body").font(.scaled(size: 9))
Text("Body").font(Font.app(size: 9))
Text("Body").font(.system(size: calculate(size: 9)))
