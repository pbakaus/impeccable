import androidx.compose.runtime.Composable
IconButton(onClick = {}, modifier = Modifier.size(32.dp)) { Icon(icon, contentDescription = "Save") } // expect: android-small-touch-target
IconToggleButton(checked = checked, onCheckedChange = {}, modifier = Modifier.height(36.dp)) { Icon(icon, contentDescription = "Save") } // expect: android-small-touch-target
CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides 0.dp) { Text("Content") } // expect: android-small-touch-target
CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides Dp.Unspecified) { Text("Content") } // expect: android-small-touch-target
IconButton(onClick = {}) { Icon(icon, contentDescription = "Save", modifier = Modifier.size(24.dp)) }
IconButton(onClick = {}, modifier = Modifier.size(48.dp)) { Icon(icon, contentDescription = "Save") }
Checkbox(checked = true, onCheckedChange = {}, modifier = Modifier.size(24.dp))
Box(modifier = Modifier.size(24.dp))
IconButton(onClick = {}, modifier = Modifier.size(24.dp).minimumInteractiveComponentSize()) { Icon(icon, contentDescription = "Save") }
IconButton(onClick = {}, modifier = Modifier.padding(8.dp).size(32.dp)) { Icon(icon, contentDescription = "Save") }
IconButton(onClick = {}, modifier = incomingModifier.size(32.dp)) { Icon(icon, contentDescription = "Save") }
IconButton(onClick = {}, modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp).size(36.dp)) { Icon(icon, contentDescription = "Save") }
