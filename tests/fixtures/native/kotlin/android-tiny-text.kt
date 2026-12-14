import androidx.compose.runtime.Composable
Text("Hi", fontSize = 8.sp) // expect: android-tiny-text
Text("Hi", fontSize = 9.sp) // expect: android-tiny-text
Text("Hi", fontSize = 10.sp) // expect: android-tiny-text
Text("Hi", fontSize = 10.5.sp) // expect: android-tiny-text
Text("Hi", fontSize = 11.sp)
Text("Hi", fontSize = 14.sp)
Text("Hi", fontSize = size)
Text("Hi")
Icon(icon, contentDescription = null)
