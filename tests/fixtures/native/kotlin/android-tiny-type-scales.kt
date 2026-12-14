import androidx.compose.runtime.Composable
val tiny = TextStyle(fontSize = 9.sp) // expect: android-tiny-text
val palette = Typography(bodySmall = TextStyle(fontSize = 8.sp)) // expect: android-tiny-text
object Fonts { val note = TextStyle(fontSize = 10.sp) } // expect: android-tiny-text
val alternative = Typography(labelSmall = TextStyle(fontWeight = FontWeight.Medium, fontSize = 7.sp)) // expect: android-tiny-text
val readable = TextStyle(fontSize = 11.sp)
val normal = Typography(bodySmall = TextStyle(fontSize = 12.sp))
val dynamic = TextStyle(fontSize = computedSize)
val inherited = TextStyle(fontWeight = FontWeight.Bold)
val fromTheme = MaterialTheme.typography.bodySmall
Text("Readable", fontSize = 14.sp)
