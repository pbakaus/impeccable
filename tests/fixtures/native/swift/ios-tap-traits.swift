import SwiftUI
Text("Act").onTapGesture { save() } // expect: ios-tap-gesture-not-button
Image("photo").onTapGesture { save() } // expect: ios-tap-gesture-not-button
HStack { Text("Act") }.onTapGesture { save() } // expect: ios-tap-gesture-not-button
VStack { Image("photo") }.onTapGesture { save() } // expect: ios-tap-gesture-not-button
Text("Act").onTapGesture { save() }.accessibilityAddTraits([.isButton])
Image("photo").onTapGesture { save() }.accessibilityAddTraits([.isImage, .isButton])
HStack { Text("Act") }.onTapGesture { save() }.accessibilityAddTraits([.isButton, .isSelected])
Text("Act").onTapGesture { save() }.accessibilityAddTraits(.isButton)
Text("Act").onTapGesture { save() }.accessibilityAction { save() }
