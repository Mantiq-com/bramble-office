// Custom themes (kn-ui usertheme.rs, the desktop's Settings > Theme): a .css file of
// `--key: value;` settings in `:root`, `@light` and `@dark` blocks. Notes on Android reads the
// colours it has a place for (accent, backgrounds, text, lines); the shapes and spacing are the
// desktop toolbar's. The suite's example themes (iOS Orange, Blue, Green, Yellow) are put in
// the themes folder once, as the desktop does.
import 'dart:io';

import 'package:flutter/services.dart';

class UserTheme {
  UserTheme._(this.name, this.path, this._common, this._light, this._dark);
  final String name, path;
  final Map<String, String> _common, _light, _dark;

  /// The theme in use (null: Notes' own look).
  static UserTheme? active;

  /// The example themes bundled with the app (kn-ui/data/themes): file name, asset.
  static const examples = [
    ('iOS Orange.css', 'assets/themes/ios-orange.css'),
    ('iOS Blue.css', 'assets/themes/ios-blue.css'),
    ('iOS Green.css', 'assets/themes/ios-green.css'),
    ('iOS Yellow.css', 'assets/themes/ios-yellow.css'),
  ];

  /// Puts the examples in `dir` once (one deleted there stays deleted; one edited keeps its edits).
  static Future<void> installExamples(String dir) async {
    final mark = File('$dir/.examples-v1');
    if (mark.existsSync()) return;
    try {
      Directory(dir).createSync(recursive: true);
      for (final (file, asset) in examples) {
        final f = File('$dir/$file');
        if (!f.existsSync()) f.writeAsStringSync(await rootBundle.loadString(asset));
      }
      mark.writeAsStringSync("The example themes were put here once; delete any you don't want.\n");
    } catch (_) {}
  }

  /// The themes in `dir`: (name, path), by name.
  static List<(String, String)> list(String dir) {
    final out = <(String, String)>[];
    try {
      for (final e in Directory(dir).listSync()) {
        if (e is! File || !(e.path.endsWith('.css') || e.path.endsWith('.bramble-theme'))) continue;
        final t = load(e.path);
        out.add((t?.name ?? e.uri.pathSegments.last.replaceAll(RegExp(r'\.[^.]*$'), ''), e.path));
      }
    } catch (_) {}
    out.sort((a, b) => a.$1.toLowerCase().compareTo(b.$1.toLowerCase()));
    return out;
  }

  /// Reads a theme file (null when it can't be read).
  static UserTheme? load(String path) {
    try {
      return parse(File(path).readAsStringSync(), path);
    } catch (_) {
      return null;
    }
  }

  static UserTheme parse(String text, String path) {
    final src = text.replaceAll(RegExp(r'/\*[\s\S]*?\*/'), '');
    final blocks = <String, Map<String, String>>{':root': {}, '@light': {}, '@dark': {}};
    for (final m in RegExp(r'(:root|@light|@dark)\s*\{([^}]*)\}').allMatches(src)) {
      final into = blocks[m.group(1)]!;
      for (final d in RegExp(r'--([a-z0-9-]+)\s*:\s*([^;]+);').allMatches(m.group(2)!)) {
        into[d.group(1)!] = d.group(2)!.trim();
      }
    }
    final stem = path.split('/').last.replaceAll(RegExp(r'\.[^.]*$'), '');
    final name = (blocks[':root']!['name'] ?? stem).replaceAll('"', '').trim();
    return UserTheme._(name.isEmpty ? stem : name, path, blocks[':root']!, blocks['@light']!, blocks['@dark']!);
  }

  String? _raw(String key, bool light) => (light ? _light : _dark)[key] ?? _common[key];

  /// The theme's word for `key` (lower case, unquoted), if it sets one.
  String? word(String key, bool light) => _raw(key, light)?.replaceAll('"', '').trim().toLowerCase();

  /// The theme's number for `key`, if it sets one.
  double? number(String key, bool light) => double.tryParse(_raw(key, light)?.trim() ?? '');

  /// The theme's colour for `key` in this appearance (null: not set, or not a colour read here).
  Color? color(String key, bool light, {int depth = 0}) {
    final v = _raw(key, light);
    if (v == null || depth > 4) return null;
    return _value(v, light, depth);
  }

  Color? _value(String v, bool light, int depth) {
    v = v.trim().toLowerCase();
    if (v == 'transparent') return const Color(0x00000000);
    if (v.startsWith('#')) {
      var h = v.substring(1);
      if (h.length == 3 || h.length == 4) h = h.split('').map((c) => '$c$c').join();
      final n = int.tryParse(h, radix: 16);
      if (n == null) return null;
      if (h.length == 6) return Color(0xFF000000 | n);
      if (h.length == 8) return Color(((n & 0xFF) << 24) | (n >> 8));
      return null;
    }
    final a = RegExp(r'^alpha\(\s*([^,]+),\s*([\d.]+)\s*%?\s*\)$').firstMatch(v);
    if (a != null) {
      final c = _value(a.group(1)!, light, depth + 1);
      final p = double.tryParse(a.group(2)!);
      if (c == null || p == null) return null;
      return c.withValues(alpha: (p / 100).clamp(0.0, 1.0));
    }
    // another setting's colour by name ("accent", "text"…)
    if (RegExp(r'^[a-z-]+$').hasMatch(v)) return color(v, light, depth: depth + 1);
    return null;
  }
}
