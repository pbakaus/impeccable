import SwiftUI
Text("Live").font(.system(size: 14)) // expect: ios-fixed-font-size
Text("Live").font(.system(size: 15)) // expect: ios-fixed-font-size
struct PhoneCard: View {
    var body: some View {
        Text("Live").font(.system(size: 18)) // expect: ios-fixed-font-size
    }
}
let card = PhoneCard()
let image = ImageRenderer(content: card.body)
PhoneCard()
ImageRenderer(content: Text("Export").font(.system(size: 8)))
ImageRenderer(content: Text("Export").font(.system(size: 9)))
UIGraphicsImageRenderer(size: size).image { context in Text("Export").font(.system(size: 8)) }
