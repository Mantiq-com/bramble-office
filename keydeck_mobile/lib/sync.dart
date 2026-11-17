// Settings > Sync on Android: the app's folder (<documents>/Bramble/<App>) kept in step with
// <server folder>/<App> on a WebDAV server by kn-sync (the engine's sync call), so it lines up
// with the computers' Documents/Bramble/<App>. The account is this app's own (Android apps can't
// share their files), with the desktop's fields (kn_ui sync.rs). Its timing is the desktop's:
// when the app starts or comes back, 5 s after a save into the folder, every minute while it's
// open, and Sync Now; always on a worker isolate. The open document is never replaced under
// the user: a newer version from the server is kept beside it (kn-sync's conflict rule).
import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'desktop/look.dart';
import 'desktop/widgets.dart';
import 'desktop/windows.dart' show DTextField;
import 'doc_files.dart';
import 'engine.dart';

/// Folders that are one document (kn-sync's packages), listed as one.
const _packages = {'key', 'pages', 'numbers'};

/// "Just now", "5 minutes ago", "3 hours ago", else the date (kn_ui sync.rs `ago`).
String ago(double secs, {DateTime? now}) {
  final t = DateTime.fromMillisecondsSinceEpoch((secs * 1000).round(), isUtc: true);
  final s = math.max(0, (now ?? DateTime.now()).toUtc().difference(t).inSeconds);
  if (s < 60) return 'Just now';
  String n(int v, String one) => '$v $one${v == 1 ? '' : 's'} ago';
  if (s < 3600) return n(s ~/ 60, 'minute');
  if (s < 86400) return n(s ~/ 3600, 'hour');
  return '${t.year.toString().padLeft(4, '0')}-${t.month.toString().padLeft(2, '0')}-${t.day.toString().padLeft(2, '0')}';
}

/// The documents in `folder` (and its folders), newest first: (path, its name in the folder).
List<(String, String)> documentsIn(String folder) {
  final out = <(String, String, DateTime)>[];
  void walk(Directory d, String rel) {
    List<FileSystemEntity> kids;
    try {
      kids = d.listSync(followLinks: false);
    } catch (_) {
      return;
    }
    for (final k in kids) {
      final name = k.path.split('/').last;
      if (name.startsWith('.')) continue;
      final r = rel.isEmpty ? name : '$rel/$name';
      final ext = extOf(name);
      if (k is Directory && !_packages.contains(ext)) {
        walk(k, r);
      } else if (openable.contains(ext)) {
        out.add((k.path, r, k.statSync().modified));
      }
    }
  }

  walk(Directory(folder), '');
  out.sort((a, b) => b.$3.compareTo(a.$3));
  return [for (final d in out) (d.$1, d.$2)];
}

class SyncRunner extends ChangeNotifier with WidgetsBindingObserver {
  SyncRunner({required this.root, required this.open, this.device, this.onChanged});

  /// Bramble's folder here; the app's is in it.
  final String root;
  String get folder => '$root/$appName';

  /// The document open now (kept as it is).
  final String? Function() open;

  /// This phone's name, for conflict copies made here.
  final String? device;

  /// A sync brought files in, or moved some (what lists them reads them again).
  final VoidCallback? onChanged;

  static const _afterSave = Duration(seconds: 5), _every = Duration(seconds: 60);

  bool running = false;
  DateTime? _savedAt, _startedAt;
  Timer? _tick;

  /// The account and the last sync (kn_sync app_call "get").
  Map<String, dynamic> account = const {};

  bool get on => account['on'] == true && account['ready'] == true;

  Map<String, Object?> _args([Map<String, Object?> more = const {}]) => {'root': root, ...more};

  void start() {
    read();
    WidgetsBinding.instance.addObserver(this);
    _tick = Timer.periodic(const Duration(seconds: 1), (_) => _due());
  }

  void read() {
    try {
      account = (syncCall('get', _args()) as Map?)?.cast<String, dynamic>() ?? const {};
    } catch (_) {}
  }

  @override
  void dispose() {
    _tick?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  /// A document was saved at `path`: synced a little later when it's in the folder.
  void saved(String path) {
    if (inFolder(folder, path)) _savedAt = DateTime.now();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // (back in the app: what changed elsewhere comes in straight away)
    if (state == AppLifecycleState.resumed) _startedAt = null;
    // (leaving it: a save not sent yet goes out)
    if (state == AppLifecycleState.paused && _savedAt != null && (_startedAt == null || _savedAt!.isAfter(_startedAt!))) now();
  }

  void _due() {
    if (running || !on) return;
    final t = DateTime.now(), st = _startedAt, sv = _savedAt;
    final due = st == null || (sv != null && sv.isAfter(st) && t.difference(sv) >= _afterSave) || t.difference(st) >= _every;
    if (due) now();
  }

  /// Sync Now (on a worker).
  Future<void> now() async {
    if (running || !on) return;
    running = true;
    _startedAt = DateTime.now();
    notifyListeners();
    Map? r;
    try {
      final o = open();
      r = await syncAsync('now', _args({'device': device ?? '', 'hold': [?o]})) as Map?;
    } catch (_) {
      // (the outcome is in the status kn-sync keeps; Settings shows it)
    }
    running = false;
    read();
    // (another sync was running: again shortly)
    if (r?['busy'] == true) _startedAt = DateTime.now().subtract(_every - _afterSave);
    if (r?['changed'] == true) onChanged?.call();
    notifyListeners();
  }

  /// The account saved (Settings' fields); what went wrong, if anything.
  String? save({required bool on, required String url, required String user, required String password, required String folder}) {
    final was = this.on;
    Object? r;
    try {
      r = syncCall('set', _args({'on': on, 'url': url, 'user': user, 'password': password, 'folder': folder}));
    } catch (e) {
      r = {'error': '$e'};
    }
    read();
    // (turned on: the first sync starts now)
    if (this.on && !was) _startedAt = null;
    notifyListeners();
    return r is Map ? r['error'] as String? : null;
  }

  /// Test Connection: null when it works, else the server's complaint.
  Future<String?> test() async {
    try {
      final r = await syncAsync('test', _args()) as Map?;
      return r?['problem'] as String?;
    } catch (e) {
      return '$e';
    }
  }

  /// The documents in the app's folder, newest first.
  List<(String, String)> documents() => documentsIn(folder);
}

/// Settings' Sync tab: kn_ui sync.rs's section in the settings window's own rows (the touch
/// style's cards, or the desktop's two columns), without what Android can't do (choosing the
/// folder, showing it in a file manager).
class SyncSection extends StatefulWidget {
  const SyncSection({super.key, required this.sync});
  final SyncRunner sync;
  @override
  State<SyncSection> createState() => _SyncSectionState();
}

class _SyncSectionState extends State<SyncSection> {
  SyncRunner get s => widget.sync;
  late final Map<String, dynamic> _a = s.account;
  late bool _on = _a['on'] == true;
  late final _url = TextEditingController(text: _a['url'] as String? ?? '');
  late final _user = TextEditingController(text: _a['user'] as String? ?? '');
  late final _password = TextEditingController(text: _a['password'] as String? ?? '');
  late final _folder = TextEditingController(text: _a['folder'] as String? ?? 'Bramble');
  bool _testing = false;

  /// Test Connection's answer: null (not asked), '' (it works) or the problem.
  String? _tested;
  String? _note;

  @override
  void initState() {
    super.initState();
    s.addListener(_refresh);
  }

  @override
  void dispose() {
    s.removeListener(_refresh);
    for (final c in [_url, _user, _password, _folder]) {
      c.dispose();
    }
    super.dispose();
  }

  void _refresh() {
    if (mounted) setState(() {});
  }

  void _save() {
    _note = s.save(on: _on, url: _url.text, user: _user.text, password: _password.text, folder: _folder.text);
    _tested = null;
  }

  bool get _ready => _url.text.trim().isNotEmpty && _user.text.trim().isNotEmpty;

  String _last() {
    if (s.running) return 'Syncing…';
    final last = (s.account['last'] as num?)?.toDouble();
    final when = last == null ? 'Never' : ago(last);
    final sum = s.account['summary'] as String? ?? '';
    return sum.isEmpty ? when : '$when — $sum';
  }

  @override
  Widget build(BuildContext context) {
    final look = LookScope.of(context);
    final touch = TouchScope.of(context);
    Widget small(String t, {Color? color}) => Text(t, style: Look.font(touch ? 13 : 9, color ?? look.textDim).copyWith(height: 1.1));
    Widget col(List<Widget> kids) => touch ? EguiColumn(children: kids) : Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [for (final (i, k) in kids.indexed) ...[if (i > 0) const SizedBox(height: 6), k]]);
    // (off: the rest greyed and still, as add_enabled_ui)
    Widget live(Widget w) => Opacity(opacity: _on ? 1 : 0.5, child: IgnorePointer(ignoring: !_on, child: w));
    Widget field(TextEditingController c, String hint, {bool password = false}) => live(Align(
          alignment: Alignment.centerLeft,
          child: DTextField(controller: c, width: 240, hint: hint, password: password, onChanged: (_) => setState(_save)),
        ));
    const red = Color(0xFFD73A2F);
    final failed = s.account['failed'] == true && !s.running;
    final presets = [for (final p in (s.account['presets'] as List? ?? const [])) (p as List).cast<String>()];
    final rows = <(String, Widget)>[
      (
        'Sync:',
        col([
          DCheckbox(
            on: _on,
            label: 'Sync the Bramble folder with a WebDAV server',
            onChanged: (v) => setState(() {
              _on = v;
              _save();
              if (v && _ready) s.now();
            }),
          ),
          small('$appName’s documents on this device are kept in step with the $appName folder on the server (Nextcloud, Koofr, a NAS…), as on your computers’ Documents/Bramble/$appName.'),
        ]),
      ),
      (
        'Service:',
        live(DCombo<String>(
          width: 180,
          text: 'Fill in the address for…',
          items: () => [for (final p in presets) DChoice(p[0], p[1])],
          onPick: (u) => setState(() {
            _url.text = u;
            _save();
          }),
        )),
      ),
      ('Address:', field(_url, 'https://…')),
      ('User name:', field(_user, '')),
      ('Password:', field(_password, 'an app password, if the service has them', password: true)),
      ('Server folder:', field(_folder, 'Bramble')),
      ('Folder here:', live(small('Bramble/$appName, in $appName’s own storage (File > Open… lists it)', color: look.text))),
      (
        'Connection:',
        live(col([
          Row(mainAxisSize: MainAxisSize.min, children: [
            DButton(
              onTap: !_ready || _testing
                  ? null
                  : () async {
                      setState(() => _testing = true);
                      final r = await s.test();
                      if (mounted) {
                        setState(() {
                          _testing = false;
                          _tested = r ?? '';
                        });
                      }
                    },
              child: Text(_testing ? 'Testing…' : 'Test Connection'),
            ),
            const SizedBox(width: 8),
            DButton(onTap: !_ready || s.running ? null : s.now, child: Text(s.running ? 'Syncing…' : 'Sync Now')),
          ]),
          if (_tested != null) small(_tested!.isEmpty ? 'The server answered: it works.' : _tested!, color: _tested!.isEmpty ? null : red),
          if (_note != null) small(_note!, color: red),
        ])),
      ),
      (
        'Last sync:',
        live(col([
          Text(_last(), style: Look.font(touch ? 16 : 13, failed ? red : look.text)),
          small('Sync never erases: deleted or replaced files are kept 30 days in the trash (here, and .bramble-trash on the server); when both sides changed a document, both are kept.'),
        ])),
      ),
    ];
    if (touch) {
      // (as the other tabs: a menu on a row with its label; the rest under a title)
      final kids = <Widget>[];
      var single = false;
      for (final (label, ctl) in rows) {
        final name = label.replaceAll(':', '');
        if (name == 'Service') {
          if (!single && kids.isNotEmpty) kids.add(const DSeparator());
          kids.add(Row(children: [Expanded(child: Text(name, maxLines: 1, overflow: TextOverflow.ellipsis, style: Look.font(16, look.text))), ctl]));
          single = true;
        } else {
          kids.addAll([DSectionTitle(name), ctl]);
          single = false;
        }
      }
      return EguiColumn(children: kids);
    }
    return Table(
      columnWidths: const {0: IntrinsicColumnWidth(), 1: FlexColumnWidth()},
      defaultVerticalAlignment: TableCellVerticalAlignment.middle,
      children: [
        for (final (i, (label, ctl)) in rows.indexed)
          TableRow(children: [
            Padding(padding: EdgeInsets.only(right: 16, bottom: i < rows.length - 1 ? 8 : 0), child: DLabel(label)),
            Padding(padding: EdgeInsets.only(bottom: i < rows.length - 1 ? 8 : 0), child: Align(alignment: Alignment.centerLeft, child: ctl)),
          ]),
      ],
    );
  }
}
