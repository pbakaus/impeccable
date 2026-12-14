import SwiftUI
let first = """
A quote sequence: \"""
Text("Example").font(.system(size: 8))
"""
Text("Live one").font(.system(size: 9)) // expect: ios-fixed-font-size, ios-tiny-text
let second = """
Another sequence: \""" and sample Text("Example").font(.system(size: 8))
"""
Text("Live two").font(.system(size: 10)) // expect: ios-fixed-font-size, ios-tiny-text
let raw = #"""
Escaped raw sequence: \#"""#
Text("Example").font(.system(size: 8))
"""#
Text("Live three").font(.system(size: 9)) // expect: ios-fixed-font-size, ios-tiny-text
let deepRaw = ##"""
Escaped raw sequence: \##"""##
Text("Example").font(.system(size: 8))
"""##
Text("Live four").font(.system(size: 10)) // expect: ios-fixed-font-size, ios-tiny-text
let ordinary = "A quote: \" Text(hi).font(.system(size: 8))"
let ordinaryRaw = #"\#" Text(hi).font(.system(size: 8))"#
Text("Style").font(.body)
Image(systemName: "gear").font(.system(size: 8))
Text("Custom").font(.custom("Face", size: 8))
