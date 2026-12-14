import SwiftUI
Label("Save", systemImage: "star").font(.system(size: 13)) // expect: ios-fixed-font-size
Button {} label: { Text("Save").font(.system(weight: .bold, size: 14, design: .rounded)) } // expect: ios-fixed-font-size
Link(destination: url) { Text("Visit").font(.system(design: .rounded, size: 15)) } // expect: ios-fixed-font-size
Label(title: { Text("Save") }, icon: { Image(systemName: "star") }).font(.system(size: 16)) // expect: ios-fixed-font-size
Image(systemName: "star").font(.system(size: 12))
Label("Save", systemImage: "star").font(.body)
Button {} label: { Image(systemName: "star") }.font(.system(size: 12)).accessibilityLabel("Save")
Text("Save").font(.system(size: scaled))
Text("Save").font(.custom("Face", size: 14, relativeTo: .body))
