import androidx.compose.runtime.Composable
Box(modifier = Modifier.size(24.dp).clickable { save() }) // expect: android-small-touch-target
Box(modifier = Modifier.height(30.dp).toggleable(value = on, onValueChange = {})) // expect: android-small-touch-target
Row(modifier = Modifier.width(20.dp).selectable(selected = true, onClick = {})) // expect: android-small-touch-target
Box(modifier = Modifier.requiredSize(32.dp).combinedClickable(onClick = {})) // expect: android-small-touch-target
IconButton(onClick = {}, modifier = Modifier.size(24.dp)) { Icon(icon, contentDescription = "Save") } // expect: android-small-touch-target
Box(modifier = Modifier.size(48.dp).clickable {})
Box(modifier = Modifier.size(24.dp).minimumInteractiveComponentSize().clickable {})
Box(modifier = Modifier.size(24.dp).padding(12.dp).clickable {})
Box(modifier = Modifier.size(24.dp))
Text("Body", fontSize = 16.sp)
