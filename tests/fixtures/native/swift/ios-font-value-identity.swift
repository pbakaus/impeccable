import SwiftUI
let baseSize = 12
let scaled = UIFontMetrics(forTextStyle: .body).scaledValue(for: baseSize)
Text("Body").font(.system(size: 14)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: 15)) // expect: ios-fixed-font-size
Text("Body").font(.custom("Family", size: 16))
struct Notice: View {
  var body: some View { content.padding(12) }
  private var content: some View {
    Text(message).font(.system(size: 14)) // expect: ios-fixed-font-size
  }
}
Notice()
Text("Body").font(.system(size: baseSize)) // expect: ios-fixed-font-size
Text("Body").font(.system(size: scaled))
Text("Body").font(.body)
Image(systemName: "star").font(.system(size: 14))
Label("Icon", systemImage: "star").labelStyle(.iconOnly).font(.system(size: 14))
