import SwiftUI
Text("Go").onTapGesture { save() } // expect: ios-tap-gesture-not-button
Image("star").onTapGesture { save() } // expect: ios-tap-gesture-not-button
HStack { Text("Go") }.onTapGesture { save() } // expect: ios-tap-gesture-not-button
VStack { Image("star") }.onTapGesture { save() } // expect: ios-tap-gesture-not-button
Text("Go").onTapGesture { save() }.accessibilityAddTraits(.isButton)
Text("Go").onTapGesture { save() }.accessibilityAction { save() }
Color.clear.onTapGesture { save() }
Text("Go").onTapGesture { isFocused = false }
Text("Go").onTapGesture { hideKeyboard() }
