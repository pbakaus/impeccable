import androidx.compose.runtime.Composable
Box(Modifier.clickable(onClickLabel = "Outer", onClick = {})) { IconButton(onClick = {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
Row(Modifier.semantics { contentDescription = "Outer" }) { FloatingActionButton(onClick = {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
Column(Modifier.clickable(onClickLabel = "Outer", onClick = {})) { Surface(onClick = {}) { Image(bitmap, contentDescription = null) } } // expect: android-icon-button-no-description
Box(Modifier.semantics(mergeDescendants = true) { contentDescription = "Outer" }) { Box(Modifier.clickable {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
IconButton(onClick = {}, modifier = Modifier.semantics { contentDescription = "Own" }) { Icon(icon, contentDescription = null) }
Box(Modifier.clickable(onClickLabel = "Own", onClick = {})) { Icon(icon, contentDescription = null) }
Box(Modifier.clearAndSetSemantics { contentDescription = "Replacement" }) { IconButton(onClick = {}) { Icon(icon, contentDescription = null) } }
Column(Modifier.clearAndSetSemantics {}) { FloatingActionButton(onClick = {}) { Icon(icon, contentDescription = null) } }
Row(Modifier.clickable {}) { Icon(icon, contentDescription = null); Text("Own text") }
IconButton(onClick = {}) { Icon(icon, contentDescription = "Own") }
