import SwiftUI
struct ImageRenderer<Content: View>: View {
    let content: Content
    var body: some View { content }
}
ImageRenderer(content: Text("Live").font(.system(size: 14))) // expect: ios-fixed-font-size
ImageRenderer(content: Text("Live").font(.system(size: 9))) // expect: ios-fixed-font-size, ios-tiny-text
ImageRenderer(content: Text("Live").font(.body))
ImageRenderer(content: Text("Live").font(.custom("Face", size: 9)))
SwiftUI.ImageRenderer(content: Text("Export").font(.system(size: 8)))
