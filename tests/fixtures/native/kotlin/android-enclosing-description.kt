import androidx.compose.runtime.Composable
IconButton(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Surface(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Box(Modifier.clickable {}) { Image(bitmap, contentDescription = null) } // expect: android-icon-button-no-description
FloatingActionButton(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Box(Modifier.clickable(onClickLabel = "Play") {}) { IconButton(onClick = {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
Box(Modifier.semantics { contentDescription = "Play" }) { IconButton(onClick = {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
Box(Modifier.clearAndSetSemantics { contentDescription = "Play" }) { IconButton(onClick = {}) { Icon(icon, contentDescription = null) } }
IconButton(onClick = {}, modifier = Modifier.semantics { contentDescription = "Play" }) { Icon(icon, contentDescription = null) }
Row { Text("Play"); Icon(icon, contentDescription = null) }
