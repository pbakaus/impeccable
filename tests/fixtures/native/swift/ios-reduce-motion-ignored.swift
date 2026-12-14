import SwiftUI
Text("Hi").animation(.linear.repeatForever(), value: tick) // expect: ios-reduce-motion-ignored
Image("star").animation(.easeInOut.repeatForever(autoreverses: true), value: tick) // expect: ios-reduce-motion-ignored
Text("Hi").animation(Animation.linear(duration: 2).repeatForever(), value: tick) // expect: ios-reduce-motion-ignored
Text("Hi").animation(.default.repeatForever(), value: tick) // expect: ios-reduce-motion-ignored
Text("Hi").animation(.default, value: tick)
Text("Hi")
Image("star")
let message = ".repeatForever()"
// .repeatForever()
