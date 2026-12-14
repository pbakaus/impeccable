import SwiftUI
Text("Live").font(.system(size: 14)) // expect: ios-fixed-font-size
Text("Live").onTapGesture { open() } // expect: ios-tap-gesture-not-button
#Preview { Text("Sample").font(.system(size: 9)) }
#Preview("Sample") { Text("Sample").onTapGesture { open() } }
struct ExampleGallery: PreviewProvider { static var previews: some View { Text("Sample").font(.system(size: 9)) } }
#if targetEnvironment(macCatalyst)
Text("Desktop").font(.system(size: 9))
#else
Text("Phone").font(.system(size: 17)) // expect: ios-fixed-font-size
#endif
#if os(tvOS) || os(watchOS)
Text("Other device").font(.system(size: 9))
#endif
Text("Live").font(.body)
#if (os(macOS) || os(tvOS)) // Other device
Text("Desktop").font(.system(size: 9))
#else
Text("Phone").font(.system(size: 18)) // expect: ios-fixed-font-size
#endif
#if DEBUG
Text("Debug").font(.system(size: 9))
#else
Text("Phone").font(.system(size: 19)) // expect: ios-fixed-font-size
#endif
