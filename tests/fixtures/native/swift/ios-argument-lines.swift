import SwiftUI
Text("Tiny").font(
    .system(
        size: 9 // expect: ios-fixed-font-size, ios-tiny-text
    )
)
Text("Tap")
    .onTapGesture { save() } // expect: ios-tap-gesture-not-button
Text("Body").font(.body)
Text("Body")
Image(systemName: "star").font(.system(size: 8))
