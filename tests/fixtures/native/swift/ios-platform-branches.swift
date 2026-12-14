import SwiftUI
Text("Phone").font(.system(size: 14)) // expect: ios-fixed-font-size
#if os(macOS)
Text("Desktop").font(.system(size: 9))
#else
Text("Phone").font(.system(size: 15)) // expect: ios-fixed-font-size
#endif
#if os(visionOS)
Text("Headset").font(.system(size: 8))
#endif
#if os(macOS)
Text("Desktop").font(.system(size: 8))
#endif
#if os(watchOS)
Text("Watch").font(.system(size: 8))
#endif
#if os(tvOS)
Text("TV").font(.system(size: 8))
#endif
Text("Body").font(.body)
