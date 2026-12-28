"""Writes demo/data.json: an invented Mac, so pictures never show anybody's real files.

Needs ImageMagick for the invented app icons. Run it from the repository root.
"""
import base64
import json
import subprocess

H, B = '/Users/maya', '/Volumes/Backup'
MB, GB = 10**6, 10**9
APPS = [  # name, version, app size, own files, days since opened, colours, letter
    ('Studio North', '4.2.1', 3.1, 2.4, 211, '#3b4cf2-#141b7a', 'S'),
    ('Pixel Loft', '12.0.3', 2.2, 1.7, 3, '#ff5f8f-#b3134a', 'P'),
    ('Drumline', '2.8', 1.4, 0.92, 402, '#25c08a-#0a6b4c', 'D'),
    ('Fernweh Maps', '7.1', 0.86, 0.61, 19, '#35b7f0-#0d5fa8', 'F'),
    ('Orbit Mail', '5.5.2', 0.42, 0.98, 0, '#ffb02e-#e2560d', 'O'),
    ('Paperkite', '1.9.4', 0.51, 0.33, 0, '#f4f1ea-#cfc6b6', 'K'),
    ('Tidepool', '3.0', 0.38, 0.29, 268, '#1fc7c7-#0b5f73', 'T'),
    ('Lumen Notes', '6.3', 0.29, 0.24, 1, '#ffe04d-#f0a400', 'L'),
    ('Harbor', '2.2.6', 0.21, 0.08, 44, '#5a6b80-#1e2833', 'H'),
    ('Sundial', '1.4', 0.12, 0.03, 8, '#ff7d52-#c22d1a', 'U'),
]


def path(app):
    return f'/Applications/{app}.app'


def icon(colours, letter):
    ink = '#5b5146' if colours.startswith('#f4') else 'white'
    png = subprocess.run(['magick', '-size', '60x60', 'gradient:' + colours, '-font', '/System/Library/Fonts/Supplemental/Arial Rounded Bold.ttf', '-pointsize', '38',
                          '-fill', ink, '-gravity', 'center', '-annotate', '+0+1', letter,
                          '(', '-size', '60x60', 'xc:black', '-fill', 'white', '-draw', 'roundrectangle 0,0 59,59 14,14', ')',
                          '-alpha', 'off', '-compose', 'CopyOpacity', '-composite', '-compose', 'Over', '-background', 'none',
                          '-extent', '72x72', '-strip', 'png:-'], capture_output=True, check=True).stdout
    return base64.b64encode(png).decode()


count = 0


def item(name, where, size, days, safe=True, note='', logo='', app='', project=None, trash=False, care=False, files=1200):
    global count
    count += 1
    return dict(id=count - 1, name=name, path=where, bytes=int(size), files=files, safe=safe, care=care, note=note, logo=logo,
                app=path(app) if app else '', project=project and project[0], top=project and project[1], trash=trash, days=days,
                drive=B if where.startswith(B) else '/')


def scan(number, groups):
    items = [i for g in groups for i in g['items']]
    for g in groups:
        g['bytes'] = sum(i['bytes'] for i in g['items'])
    return dict(groups=groups, bytes=sum(i['bytes'] for i in items), safeBytes=sum(i['bytes'] for i in items if i['safe']),
                fullDiskAccess=True, trashLocked=False, scan=number, seconds=6.4, stopped=False)


def group(id, title, about, *items):
    return dict(id=id, title=title, about=about, items=list(items))


C = H + '/Library/Caches/'
daily = scan(1, [
    group('caches', 'App caches', 'Apps make these again by themselves.',
          item('Studio North', C + 'com.example.studionorth', 2.31 * GB, 211, app='Studio North'),
          item('Drumline', C + 'com.example.drumline', 1.12 * GB, 402, app='Drumline'),
          item('Pixel Loft', C + 'com.example.pixelloft', 940 * MB, 3, False, 'Used this week', app='Pixel Loft'),
          item('Fernweh Maps', C + 'com.example.fernweh', 688 * MB, 19, app='Fernweh Maps'),
          item('Tidepool', C + 'com.example.tidepool', 402 * MB, 268, app='Tidepool'),
          item('Harbor', C + 'com.example.harbor', 96 * MB, 44, app='Harbor')),
    group('trash', 'Trash', 'Already thrown away.', item('Trash', H + '/.Trash', 3.72 * GB, 12, False, 'Look inside first if you are not sure.', files=318)),
    group('installers', 'Old installers', 'Their apps are already installed.',
          item('Studio North 4.2.dmg', H + '/Downloads/Studio North 4.2.dmg', 1.26 * GB, 214, False, trash=True, files=1),
          item('Drumline.pkg', H + '/Downloads/Drumline.pkg', 610 * MB, 405, False, trash=True, files=1)),
    group('logs', 'Logs', 'Notes that programs leave behind.',
          item('Diagnostic reports', H + '/Library/Logs/DiagnosticReports', 118 * MB, 9),
          item('Orbit Mail', H + '/Library/Logs/Orbit Mail', 64 * MB, 8, app='Orbit Mail')),
])
K = H + '/Code/'


def project(name, *parts, days=200, root=K):
    return [item(n, f'{root}{name}/{n}', size, days, False, note, logo, project=(name, root + name), files=files)
            for n, size, note, logo, files in parts]


count = 0
dev = scan(2, [
    group('projects', 'Project leftovers', 'Built again when you need them.',
          *project('garden-planner', ('node_modules', 1.62 * GB, 'npm install brings it back', 'node_modules', 84210), ('.next', 780 * MB, 'Next build', 'next', 5120), days=236),
          *project('tiny-raytracer', ('target', 4.18 * GB, 'cargo build brings it back', 'target', 21800), days=131),
          *project('recipe-box', ('build', 1.34 * GB, 'Flutter build', 'build', 7400), ('.dart_tool', 412 * MB, 'Dart cache', 'dart_tool', 910), days=318),
          *project('weather-notebook', ('.venv', 1.08 * GB, 'Python packages', 'python', 30200), days=74),
          *project('old-portfolio', ('node_modules', 690 * MB, 'npm install brings it back', 'node_modules', 41200), days=702, root=B + '/Archive/')),
    group('developer', 'Developer tools', 'Downloaded again when needed.',
          item('npm', H + '/.npm/_cacache', 2.44 * GB, 5, False, 'Downloaded packages', 'npm', files=90120),
          item('Gradle', H + '/.gradle/caches', 3.05 * GB, 96, True, 'Downloaded packages', 'gradle', files=40110),
          item('Cargo', H + '/.cargo/registry/cache', 820 * MB, 11, False, 'Downloaded packages', 'target', files=960),
          item('Homebrew', C + 'Homebrew', 640 * MB, 33, True, 'Old downloads', 'homebrew', files=88)),
    group('xcode', 'Xcode and simulators', 'Made again by Xcode.',
          item('DerivedData', H + '/Library/Developer/Xcode/DerivedData', 5.7 * GB, 62, True, 'Build results', 'xcode', files=61000),
          item('iOS 17 simulator', '/Library/Developer/CoreSimulator/iOS17', 7.1 * GB, 390, False, 'Can be downloaded again', 'xcode', care=True)),
])


def file(name, folder, size, days, **more):
    return dict(name=name, path=f'{folder}/{name}', bytes=int(size), days=days, folder=False, **more)


M, P, D = H + '/Movies', H + '/Pictures', H + '/Downloads'
clutter = dict(
    copies=[file('lake sunset (1).mov', D, 1.84 * GB, 97, keep=M + '/lake sunset.mov', project=False),
            file('IMG_2041 copy.heic', H + '/Desktop', 6.2 * MB, 61, keep=P + '/IMG_2041.heic', project=False),
            file('guitar take 3 (1).wav', D, 212 * MB, 148, keep=H + '/Music/guitar take 3.wav', project=False),
            file('city map (2).pdf', D, 38 * MB, 205, keep=H + '/Documents/city map.pdf', project=False),
            file('city map (1).pdf', D, 38 * MB, 206, keep=H + '/Documents/city map.pdf', project=False)],
    large=[file('mountain trip 4K.mov', M, 9.4 * GB, 344, project=False), file('photo library 2023.zip', B + '/Archive', 7.8 * GB, 611, project=False),
           file('lake sunset.mov', M, 1.84 * GB, 98, project=False), file('piano lessons.mp4', M, 1.2 * GB, 52, project=False),
           file('sound pack.zip', D, 890 * MB, 133, project=False), file('poster layers.psd', H + '/Documents/Posters', 640 * MB, 27, project=False),
           file('field recording.wav', H + '/Music', 480 * MB, 240, project=False)],
    downloads=[file('sound pack.zip', D, 890 * MB, 133), file('guitar take 3 (1).wav', D, 212 * MB, 148), file('brochure.pdf', D, 24 * MB, 301)],
    shots=[file(f'Screenshot {n}.png', H + '/Desktop', (2 + n % 4) * MB, 400 - n * 21, project=False) for n in range(1, 13)], stopped=False)
protect = dict(
    guards=[dict(name=n, note=t, on=on, pane=p) for n, t, on, p in [
        ('Disk lock (FileVault)', 'Nobody can read your disk without your password.', True, 'vault'),
        ('Firewall', 'Any program may receive connections from outside.', False, 'wall'),
        ('App check (Gatekeeper)', 'New apps are checked before they first open.', True, 'gate'),
        ('System lock (SIP)', 'Nothing can change macOS itself.', True, ''),
        ('Security updates', 'Urgent fixes install by themselves.', True, 'updates'),
        ('macOS updates', 'New versions install by themselves.', True, 'updates')]],
    starters=[dict(name=n, note=t, state=s, path=f'{H}/Library/LaunchAgents/{n}.plist', program=f'/Applications/{n}', bytes=1200, folder=False, lock=None) for n, t, s in [
        ('Old Printer Helper', 'Its program is gone.', 'broken'), ('com.example.sync', 'Nobody signed this program.', 'unknown'),
        ('backup-photos', 'Runs a script on this Mac.', 'script'), ('Orbit Mail', 'From Orbit Mail GmbH', 'known')]],
    unsigned=[dict(name='Sundial', path=path('Sundial'))])
apps = dict(
    apps=[dict(id='com.example.' + n.lower().replace(' ', ''), name=n + '.app', title=n, path=path(n), version=v, bytes=int(b * GB), days=d, folder=True, extra=0,
               **{'with': [dict(path=f'{H}/Library/Application Support/{n}', bytes=int(w * GB))]}) for n, v, b, w, d, _, _ in APPS],
    lost=[dict(name=n, path=f'{H}/Library/{w}/{n}', bytes=int(s * MB), note=w, folder=True) for n, w, s in [
        ('com.example.oldchat', 'Containers', 742), ('Sketchpad 2', 'Application Support', 318), ('com.example.gamehub', 'Caches', 96)]])
servers = [dict(name=n, app=a, path=a, folder=f, pid=p, ports=o, open=e) for n, a, f, p, o, e in [
    ('Node', '/usr/local/bin/node', K + 'garden-planner', 4121, [3000], True), ('Python', '/usr/bin/python3', K + 'weather-notebook', 5310, [8888], False)]]
care = dict(count=23, online=False, servers=servers,
            projects=[dict(name=n, path=K + n, remote=r, ahead=a, changed=c, stashed=s, days=d) for n, r, a, c, s, d in [
                ('tiny-raytracer', False, 0, 6, 0, 131), ('garden-planner', True, 4, 12, 1, 236), ('recipe-box', True, 1, 0, 0, 318), ('weather-notebook', True, 0, 3, 0, 74)]],
            versions=[dict(title=t, logo=l, name=t, path=f'{H}/{p}', bytes=int(b * GB), folder=True, lock=k) for t, l, p, b, k in [
                ('Rust 1.94', 'target', '.rustup/toolchains/1.94', 1.31, 'the newest'), ('Rust 1.81', 'target', '.rustup/toolchains/1.81', 1.22, None),
                ('Node 24', 'node_modules', '.nvm/versions/node/v24', .19, 'the newest'), ('Node 18', 'node_modules', '.nvm/versions/node/v18', .17, None),
                ('Python 3.10', 'python', '.pyenv/versions/3.10', .34, None)]])
online = dict(asked=1842, error=None,
              problems=[dict(name='garden-planner', path=K + 'garden-planner', hits=[dict(name='example-parser', version='2.1.0'), dict(name='demo-router', version='0.9.4')])],
              brew=[dict(name=n, old=o, new=w) for n, o, w in [('example-tool', '7.1.0', '8.0.1'), ('demo-cli', '2.60.0', '2.63.2')]],
              npm=[dict(name='example-cli', old='5.4.0', new='5.9.1')])


def folder(name, size, files, kids=None, lock=None):
    return dict(name=name, path=f'{H}/{name}', bytes=int(size * GB), files=files, folder=True, open=False, lock=lock)


space = [folder('Movies', 61.4, 412), folder('Pictures', 48.2, 18230), folder('Library', 37.9, 402110, lock='macOS and your apps need it'), folder('Code', 29.6, 611040),
         folder('Music', 18.3, 2210), folder('Documents', 12.7, 5120), folder('Downloads', 9.8, 640), folder('.rustup', 2.9, 41200), folder('.gradle', 3.4, 40900),
         folder('Desktop', 1.6, 88), folder('.npm', 2.4, 90120)]
space.sort(key=lambda i: -i['bytes'])
W = f'{H}/Library/Group Containers/group.net.whatsapp.WhatsApp.shared/'
wchats = [('Paper boats club', 'group'), ('Lena', 'person'), ('Lake house 2026', 'group'), ('Tom', 'person'), ('Flat 4B', 'group'), ('Aunt Rosa', 'person'), ('Weekend walks', 'group'), ('Noor', 'person'), ('Garden news', 'channel'), ('Status updates', 'status')]
wfiles, T = [], 1798000000
for c, (n, big) in enumerate([(46, 9), (38, 6), (31, 12), (22, 4), (19, 5), (14, 3), (12, 4), (9, 2), (7, 1), (5, 1)]):
    for i in range(n):
        k = 'video' if i % 7 == 3 else 'voice' if i % 6 == 5 else 'document' if i % 9 == 4 else 'photo'
        size = {'video': big * 6.3 + i, 'voice': .11, 'document': .8 + i % 4, 'photo': .28 + (i * 7 % 10) / 9}[k]
        days = (i * 11 + c * 5) % 260
        wfiles.append(dict(path=f"{W}Message/Media/{c}/{i}.{dict(video='mp4', voice='opus', document='pdf', photo='jpg')[k]}", chat=c, kind=k, bytes=int(size * 1e6), time=T - days * 86400, days=days,
                           title=['Train tickets.pdf', 'Recipe cards.pdf', 'House rules.pdf', 'Song list.pdf'][i % 4] if k == 'document' else '', mine=i % 3 == 0, star=i == 6, copy=i % 13 == 8, also=0, seconds=14 + i * 3 if k in ('video', 'voice') else 0))
whatsapp = dict(there=True, locked=False, error=None, chats=[dict(name=n, kind=k, face=None) for n, k in wchats], files=wfiles,
                caches=[dict(path=W + 'Library/Caches/' + n, name=n, bytes=int(b * 1e6), folder=True, what=w, lock=False) for n, b, w in [('Pictures from links', 61, 'Cache'), ('Search helper', 22, 'Cache'), ('app.log', 4, 'Logs')]])
S = '/System/Applications/'
heavy = [dict(name=n, path=p, memory=int(m * GB), count=c, cpu=u, canQuit=True) for n, p, m, c, u in [
    ('Safari', '/Applications/Safari.app', 2.64, 14, 11.2), ('Photos', S + 'Photos.app', 1.38, 4, 22.7), ('Music', S + 'Music.app', .71, 3, 3.1), ('Mail', S + 'Mail.app', .52, 3, .6),
    ('Maps', S + 'Maps.app', .44, 2, 1.4), ('Calendar', S + 'Calendar.app', .21, 2, .1), ('Notes', S + 'Notes.app', .18, 1, .2), ('Preview', S + 'Preview.app', .15, 1, 0)]]
data = dict(
    health=dict(health=dict(memoryTotal=17179869184, memoryFree=41, swapUsed=int(1.1 * GB), diskTotal=494 * GB, diskFree=112 * GB, cpu=18, cores=10, fullDiskAccess=True,
                            drives=[dict(name='Macintosh HD', id='/', total=494 * GB, free=112 * GB), dict(name='Backup', id=B, total=1000 * GB, free=418 * GB)]), apps=heavy),
    daily=daily, developer=dev, clutter=clutter, whatsapp=whatsapp, protect=protect, installed=apps, dev=care, servers=servers, online=online,
    space=dict(path=H, home=H, root=H, bytes=sum(i['bytes'] for i in space), items=space, more=0, done=True, seen=sum(i['bytes'] for i in space), files=1212000, reading=False),
    icons={path(a[0]): [a[0], icon(a[5], a[6])] for a in APPS})
json.dump(data, open('demo/data.json', 'w'), indent=1, ensure_ascii=False)
