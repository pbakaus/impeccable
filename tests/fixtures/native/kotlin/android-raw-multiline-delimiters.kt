import androidx.compose.runtime.Composable
val first = """Backslash is raw: \"""
Text("Live one", fontSize = 9.sp) // expect: android-tiny-text
val second = """Another backslash: \"""
Text("Live two", fontSize = 10.sp) // expect: android-tiny-text
val third = """Two backslashes: \\"""
Text("Live three", fontSize = 8.sp) // expect: android-tiny-text
val fourth = """Raw sample: Text("Tiny", fontSize = 8.sp) \"""
Text("Live four", fontSize = 9.sp) // expect: android-tiny-text
val sample = "Text(hi, fontSize = 8.sp)"
val template = "${run { "Text(hi, fontSize = 8.sp)" }}"
Text("Body", fontSize = 14.sp)
Text("Style", style = MaterialTheme.typography.bodyMedium)
Icon(icon, contentDescription = null)
