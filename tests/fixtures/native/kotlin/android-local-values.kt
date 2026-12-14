import androidx.compose.runtime.Composable
val tiny = 9.sp
Text("Tiny", fontSize = tiny) // expect: android-tiny-text
const val target = 26
Box(Modifier.size(target.dp).clickable {}) // expect: android-small-touch-target
Text("Tiny", fontSize = if (compact) 9.sp else 14.sp) // expect: android-tiny-text
Box(Modifier.size(if (compact) 26.dp else 48.dp).clickable {}) // expect: android-small-touch-target
val comfortable = 48.dp
Box(Modifier.size(comfortable).clickable {})
Text("Body", fontSize = 14.sp)
Text("Body", fontSize = computed)
Box(Modifier.size(computed).clickable {})
Icon(icon, contentDescription = "Save")
val size = 9.sp
LazyColumn { items(sizes) { size -> Text("Body", fontSize = size) } }
