import SwiftUI
var content: some View { titleView }
content.font(.system(size: 9)) // expect: ios-fixed-font-size, ios-tiny-text
func boxed<Content: View>(@ViewBuilder content: () -> Content) -> some View {
    content().font(.system(size: 8)) // expect: ios-fixed-font-size, ios-tiny-text
}
func decorated<Content: View>(content: Content) -> some View {
    content.font(Font.system(size: 10).weight(.medium)) // expect: ios-fixed-font-size, ios-tiny-text
}
externalView.padding(4).font(.custom("Face", fixedSize: 9)) // expect: ios-fixed-font-size, ios-tiny-text
var picture: some View { Image(systemName: "sun.max") }
picture.font(.system(size: 8))
let glyph = Image(systemName: "moon")
glyph.resizable().font(.system(size: 9))
Image("art").font(.system(size: 9))
Label("Weather", systemImage: "cloud").font(.system(size: 9)).labelStyle(.iconOnly)
content.font(.custom("Face", size: 8))
content.font(.body)
func explicitIcon(_ picture: Image) -> some View { picture.font(.system(size: 9)) }
var iconLabel: some View { Label("Weather", systemImage: "cloud").labelStyle(.iconOnly) }
iconLabel.font(.system(size: 8))
struct GlyphLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View { configuration.icon.font(.system(size: 9)) }
}
