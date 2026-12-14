import SwiftUI
let seed = 9
let adjusted = UIFontMetrics.default.scaledValue(for: seed)
Text("Raw").font(.system(size: seed)) // expect: ios-fixed-font-size, ios-tiny-text
let alias = seed
Text("Raw alias").font(.system(size: alias)) // expect: ios-fixed-font-size, ios-tiny-text
enum TypeValues { static let small = 10 }
let adjustedStatic = UIFontMetrics(forTextStyle: .caption).scaledValue(for: TypeValues.small)
Text("Raw static").font(.system(size: TypeValues.small)) // expect: ios-fixed-font-size, ios-tiny-text
let face = UIFont.boldSystemFont(ofSize: 8) // expect: ios-fixed-font-size, ios-tiny-text
let adjustedFace = UIFontMetrics.default.scaledFont(for: face)
Text("Raw face").font(Font(face))
Text("Adjusted").font(.system(size: adjusted))
Text("Adjusted static").font(.system(size: adjustedStatic))
Text("Adjusted face").font(Font(adjustedFace))
let adjustedAlias = adjusted
Text("Adjusted alias").font(.system(size: adjustedAlias))
let onlyAdjustedFace = UIFont.systemFont(ofSize: 9)
let faceAlias = onlyAdjustedFace
let finalFace = UIFontMetrics.default.scaledFont(for: faceAlias)
Text("Only adjusted").font(Font(finalFace))
Text("Inline").font(Font(UIFontMetrics.default.scaledFont(for: UIFont.systemFont(ofSize: 9))))
@ScaledMetric var scaledCaption = 9
Text("Scaled metric").font(.system(size: scaledCaption))
let aliasFace = UIFont.systemFont(ofSize: 9) // expect: ios-fixed-font-size, ios-tiny-text
let rawAliasFace = aliasFace
let adjustedAliasFace = UIFontMetrics.default.scaledFont(for: rawAliasFace)
Text("Raw alias face").font(Font(rawAliasFace))
