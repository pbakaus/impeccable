import SwiftUI
Group { Text("Details") }.onTapGesture { open() } // expect: ios-tap-gesture-not-button
LazyVStack { Text("Details") }.onTapGesture { open() } // expect: ios-tap-gesture-not-button
var entry: some View { HStack { Text("Details") } }
entry.onTapGesture { open() } // expect: ios-tap-gesture-not-button
struct CardLabel: View { var body: some View { Text("Details") } }
CardLabel().onTapGesture { open() } // expect: ios-tap-gesture-not-button
CardLabel().onTapGesture { open() }.accessibilityAddTraits(.isButton)
CardLabel().onTapGesture { open() }.accessibilityAction { open() }
Group { Text("Dismiss") }.onTapGesture { isFocused = false }
Color.clear.onTapGesture { isFocused = false }
Image("decoration")
TextField("Entry", text: $entry).onTapGesture { activeField = .entry }
Text("Zoom").onTapGesture(count: 2) { zoom() }
Group { Text("Zoom") }.onTapGesture(count: requestedTaps) { zoom() }
struct NamedAction: View { var body: some View { Text("Action").accessibilityAddTraits(.isButton) } }
NamedAction().onTapGesture { open() }
