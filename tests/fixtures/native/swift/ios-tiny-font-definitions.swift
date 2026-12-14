import SwiftUI
let captionFont = Font.system(size: 9) // expect: ios-fixed-font-size, ios-tiny-text
extension Font {
    static let fine = Font.custom("Face", fixedSize: 8) // expect: ios-fixed-font-size, ios-tiny-text
    static var small: Font { .system(size: 10, weight: .regular) } // expect: ios-fixed-font-size, ios-tiny-text
}
let uiCaption = UIFont.boldSystemFont(ofSize: 9) // expect: ios-fixed-font-size, ios-tiny-text
let regular = Font.system(size: 14) // expect: ios-fixed-font-size
let relative = Font.custom("Face", size: 9)
let familyName = UIFont.systemFont(ofSize: 9).familyName
let descriptorFont = UIFont.systemFont(ofSize: 8)
let descriptor = descriptorFont.fontDescriptor
let scaledFont = UIFontMetrics.default.scaledFont(for: UIFont.systemFont(ofSize: 9))
Image(systemName: "bell").font(.system(size: 9))
extension UIFont {
    static var compact: UIFont { .systemFont(ofSize: 8) } // expect: ios-fixed-font-size, ios-tiny-text
    static var branded: UIFont { UIFont(name: "Face", size: 9)! } // expect: ios-fixed-font-size, ios-tiny-text
}
let iconFace = Font.system(size: 8)
Image(systemName: "sun.max").font(iconFace)
let inferredFace: Font = .system(size: 9) // expect: ios-fixed-font-size, ios-tiny-text
let inferredUIKit: UIFont = .init(name: "Face", size: 10)! // expect: ios-fixed-font-size, ios-tiny-text
let minimumFace = UIFont.systemFont(ofSize: 1)
// A one-point UIKit template stored as a font preference does not draw text.
preferences.font = UIFont(name: "Face", size: 1)
preferences.font = UIFont.systemFont(ofSize: 1).rounded()
extension Font {
    static var returning: Font { return .system(size: 10) } // expect: ios-fixed-font-size, ios-tiny-text
}
