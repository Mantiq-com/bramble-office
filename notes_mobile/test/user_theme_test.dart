import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:notes/theme.dart';
import 'package:notes/user_theme.dart';

void main() {
  test('the iOS Yellow example reads its accent, backgrounds and washes per appearance', () {
    final t = UserTheme.parse(File('assets/themes/ios-yellow.css').readAsStringSync(), '/x/iOS Yellow.css');
    expect(t.name, 'iOS Yellow');
    expect(t.color('accent', true), const Color(0xFFFFCC00));
    expect(t.color('accent', false), const Color(0xFFFFD60A));
    expect(t.color('canvas-bg', true), const Color(0xFFF2F2F7));
    expect(t.color('canvas-bg', false), const Color(0xFF000000));
    // alpha(accent, 10%) and a name pointing at another setting
    expect(t.color('control-hover-bg', true)!.a, closeTo(0.10, 0.01));
    expect(t.color('icon-color', true), const Color(0xFFFFCC00));
    expect(t.color('text', true), isNull);
  });

  test('all four examples parse with a name', () {
    for (final (file, asset) in UserTheme.examples) {
      final t = UserTheme.parse(File(asset).readAsStringSync(), '/x/$file');
      expect(t.name, file.replaceAll('.css', ''));
      expect(t.color('accent', true), isNotNull);
    }
  });

  test('a chosen theme reaches Notes: its icons, button shape and accent, and redraws the app', () {
    final before = notesTheme(Brightness.light);
    UserTheme.active = UserTheme.parse(File('assets/themes/ios-orange.css').readAsStringSync(), '/x/iOS Orange.css');
    final p = Palette.lightPalette;
    expect(p.accent, const Color(0xFFFF9500));
    expect(p.themeIcon, const Color(0xFFFF9500));
    expect(p.buttonRadius(48), 10);
    expect(notesTheme(Brightness.light) == before, isFalse);
    // iOS Yellow (Notes' own yellow) still shows: yellow icons, rounded squares
    UserTheme.active = UserTheme.parse(File('assets/themes/ios-yellow.css').readAsStringSync(), '/x/iOS Yellow.css');
    expect(Palette.darkPalette.themeIcon, const Color(0xFFFFD60A));
    expect(Palette.darkPalette.buttonRadius(48), 10);
    UserTheme.active = null;
    expect(p.buttonRadius(48), 24);
    expect(p.themeIcon, isNull);
  });
}
