import SwiftUI
struct FixedCopy: ViewModifier { func body(content: Content) -> some View { content.font(.system(size: 14)) } } // expect: ios-fixed-font-size
Text("Body").modifier(FixedCopy())
struct NarrowLabel: LabelStyle { func makeBody(configuration: Configuration) -> some View { configuration.title.font(.system(size: 13)) } } // expect: ios-fixed-font-size
Label("Body", systemImage: "star").labelStyle(NarrowLabel())
@ViewBuilder func Copy(size: CGFloat) -> some View { Text("Body").font(.system(size: size)) }
Copy(size: 14) // expect: ios-fixed-font-size
Copy(size: computed)
Text("Body").font(.body)
Image(systemName: "star").font(.system(size: 14))
Text("Body")
struct CopyView: View { let pointSize: CGFloat; var body: some View { Text("Body").font(.system(size: pointSize)) } }
CopyView(pointSize: 14) // expect: ios-fixed-font-size
struct IconFont: ViewModifier { func body(content: Content) -> some View { content.font(.system(size: 14)) } }
Image(systemName: "star").modifier(IconFont())
@ViewBuilder func DetailCopy(pointSize localSize: CGFloat) -> some View { Text("Body").font(.system(size: localSize)) }
DetailCopy(pointSize: 14) // expect: ios-fixed-font-size
@ViewBuilder var finePrint: some View { Text("Body").font(.system(size: 13)) } // expect: ios-fixed-font-size
VStack { finePrint }
struct ExplicitCopy: View { let pointSize: CGFloat; var body: some View { Text("Body").font(.system(size: self.pointSize)) } }
ExplicitCopy(pointSize: 14) // expect: ios-fixed-font-size
enum CopyMetrics { static let pointSize = 14 }
@ViewBuilder func StaticCopy() -> some View { Text("Body").font(.system(size: CopyMetrics.pointSize)) } // expect: ios-fixed-font-size
StaticCopy()
struct CaptionStyle: ButtonStyle { func makeBody(configuration: Configuration) -> some View { configuration.label.font(.system(size: 14)) } } // expect: ios-fixed-font-size
Button("Read") {}.buttonStyle(CaptionStyle())
Button {} label: { Image(systemName: "play") }.buttonStyle(CaptionStyle())
