import SwiftUI
Text("Hi").font(.system(size: 12)) // expect: ios-fixed-font-size
Text("Hi").font(.custom("Face", size: 14))
Text("Hi").font(Font.system(size: 16)) // expect: ios-fixed-font-size
Text("Hi").font(.system(size: 20, weight: .bold)) // expect: ios-fixed-font-size
Image(systemName: "star").font(.system(size: 12))
Text("Hi").font(.body)
Text("Hi").font(.system(size: scaled))
Text("Hi").font(.custom("Face", size: 14, relativeTo: .body))
Text("Hi").font(.custom("Face", fixedSize: 14)) // expect: ios-fixed-font-size
