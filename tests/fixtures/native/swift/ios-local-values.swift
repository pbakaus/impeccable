import SwiftUI
let bodySize: CGFloat = 14
Text("Body").font(.system(size: bodySize)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: compact ? 14 : dynamicSize)) // expect: ios-fixed-font-size
Image(systemName: "star").font(.system(size: bodySize))
Text("Body").font(.system(size: dynamicSize))
Text("Body").font(.body)
let size = 14.0
func DynamicLocal() -> some View { var size = runtime; return Text("Body").font(.system(size: size)) }
struct DynamicStored: View { let size: CGFloat; var body: some View { Text("Body").font(.system(size: size)) } }
func DynamicParameter(size: CGFloat) -> some View { Text("Body").font(.system(size: size)) }
DynamicParameter(size: runtime)
DynamicStored(size: runtime)
let pointSize = 14
ForEach(pointSizes) { pointSize in Text("Body").font(.system(size: pointSize)) }
