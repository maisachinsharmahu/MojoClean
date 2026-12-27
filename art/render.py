"""Renders MojoClean's own 3D art. Everything is modelled here, from scratch.
usage: python art/render.py <name> <pixels> <samples>"""
import math, os, sys
import bpy
from mathutils import Vector

name, px, samples = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene


def rgb(h):
    c = [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    return [x / 12.92 if x <= .04045 else ((x + .055) / 1.055) ** 2.4 for x in c] + [1]


def material(color, rough=.18, coat=1, glass=0, glow=0, soft=0, second=None):
    m = bpy.data.materials.new('m')
    m.use_nodes = True
    n, link = m.node_tree.nodes, m.node_tree.links
    b = n['Principled BSDF']
    b.inputs['Base Color'].default_value = rgb(color)
    b.inputs['Roughness'].default_value = rough
    b.inputs['Coat Weight'].default_value = coat
    b.inputs['Coat Roughness'].default_value = .04
    b.inputs['Transmission Weight'].default_value = glass
    b.inputs['Subsurface Weight'].default_value = soft
    b.inputs['Subsurface Radius'].default_value = (.5, .25, .3)
    b.inputs['Emission Color'].default_value = rgb(color)
    b.inputs['Emission Strength'].default_value = glow
    if second:  # colour melts from bottom to top
        co, sep, ramp = n.new('ShaderNodeTexCoord'), n.new('ShaderNodeSeparateXYZ'), n.new('ShaderNodeValToRGB')
        ramp.color_ramp.elements[0].color, ramp.color_ramp.elements[1].color = rgb(second), rgb(color)
        ramp.color_ramp.elements[0].position, ramp.color_ramp.elements[1].position = .12, .85
        link.new(co.outputs['Generated'], sep.inputs[0])
        link.new(sep.outputs['Z'], ramp.inputs[0])
        link.new(ramp.outputs[0], b.inputs['Base Color'])
    return m


def finish(mat, smooth=0):
    o = bpy.context.object
    if smooth:
        s = o.modifiers.new('s', 'SUBSURF')
        s.levels = s.render_levels = smooth
    bpy.ops.object.shade_smooth()
    o.data.materials.append(mat)
    return o


def ball(at, size, mat, turn=(0, 0, 0)):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=96, ring_count=48, location=at, rotation=turn)
    bpy.context.object.scale = size if isinstance(size, tuple) else (size,) * 3
    return finish(mat)


def tube(points, radius, mat):
    c = bpy.data.curves.new('c', 'CURVE')
    c.dimensions, c.bevel_depth, c.bevel_resolution, c.use_fill_caps = '3D', radius, 10, True
    s = c.splines.new('NURBS')
    s.points.add(len(points) - 1)
    for p, q in zip(s.points, points):
        p.co = (*q, 1)
    s.use_endpoint_u, s.order_u, s.resolution_u = True, 3, 24
    o = bpy.data.objects.new('c', c)
    scene.collection.objects.link(o)
    c.materials.append(mat)
    return o


def lamp(at, size, power, color='#ffffff', aim=(0, 0, 0)):
    d = bpy.data.lights.new('l', 'AREA')
    d.energy, d.size, d.color = power, size, rgb(color)[:3]
    o = bpy.data.objects.new('l', d)
    o.location = at
    o.rotation_euler = (Vector(aim) - Vector(at)).to_track_quat('-Z', 'Y').to_euler()
    scene.collection.objects.link(o)
    return o


def mojo(mood='happy'):
    """Pearl body, dark glass face, orange lights."""
    pearl = material('#fbf8f4', .24, 1, soft=.12, second='#d9d2ca')
    white = material('#ffffff', .2, 1)
    glow = material('#ff8a1f', .3, 0, glow=1.1)
    b = ball((0, 0, 0), (1.14, .98, 1.02), pearl)
    for v in b.data.vertices:  # squarer than a ball, heavier at the bottom
        c = v.co
        k = 1 + .07 * math.sin(2 * math.atan2(abs(c.z), abs(c.x) + 1e-6)) ** 2 + (.05 * -c.z if c.z < 0 else 0)
        c.x, c.z = c.x * k, c.z * k
    fx, fz, fy, fd = .86, .6, -.5, .6  # the face: half width, half height, centre, depth
    ball((0, fy, .1), (fx, fd, fz), material('#0c0a09', .06, 1))
    on = lambda x, z, out=.0: (x, fy - fd * math.sqrt(max(.02, 1 - (x / fx) ** 2 - ((z - .1) / fz) ** 2)) - out, z)
    arc = lambda pts, w: (tube([on(x, z, .012) for x, z in pts], w, glow))
    up, shift = mood == 'party', .07 if mood == 'search' else 0
    for s in (-1, 1):
        x = s * .34 + shift
        if mood == 'button':  # the word is written on the face by the app
            ball((s * 1.2, -.1, .1), (.13, .3, .3), white)
            ball((s * 1.29, -.12, .1), (.07, .17, .17), glow)
            continue
        if up:
            arc([(x - .13, .12), (x - .09, .26), (x + .09, .26), (x + .13, .12)], .046)
        elif mood == 'sleep':
            arc([(x - .13, .18), (x - .08, .08), (x + .08, .08), (x + .13, .18)], .04)
        else:
            (ball(on(x, .17), (.125, .045, .2), glow, (0, 0, s * .28)))
        ball((s * 1.2, -.1, .1), (.13, .3, .3), white)
        (ball((s * 1.29, -.12, .1), (.07, .17, .17), glow))
        ball((s * (1.42 if up else 1.4), -.42, .62 if up else -.46), (.2, .2, .27), pearl, (0, s * (.6 if up else -.45), 0))
        ball((s * .44, -.34, -1.08), (.3, .38, .15), white)
    if mood == 'button':
        pass
    elif up:
        (ball(on(0, -.12), (.13, .04, .09), glow))
    elif mood == 'sleep':
        (ball(on(0, -.14), (.045, .03, .05), glow))
    else:
        arc([(-.15 + shift, -.13), (-.08 + shift, -.24), (.08 + shift, -.24), (.15 + shift, -.13)], .034)
    tube([(0, 0, .98), (0, 0, 1.2), (0, 0, 1.3)], .045, white)
    (ball((0, 0, 1.4), .125, glow))
    if mood == 'search':
        at = (1.2, -1.15, -.32)
        bpy.ops.mesh.primitive_torus_add(location=at, rotation=(math.pi / 2, 0, 0), major_radius=.37, minor_radius=.062, major_segments=96, minor_segments=32)
        finish(white)
        lens = material('#ffffff', .0, 0, glass=1)
        lens.node_tree.nodes['Principled BSDF'].inputs['IOR'].default_value = 1.15
        ball(at, (.34, .05, .34), lens)
        tube([(1.42, -1.14, -.64), (1.52, -1.12, -.8), (1.64, -1.1, -.98)], .08, white)


def box(at, size, mat, round_=.2, turn=(0, 0, 0)):
    bpy.ops.mesh.primitive_cube_add(size=1, location=at, rotation=turn)
    o = bpy.context.object
    o.scale = size
    bpy.ops.object.transform_apply(location=False, rotation=False)
    v = o.modifiers.new('b', 'BEVEL')
    v.width, v.segments = round_, 12
    return finish(mat)


def slab(points, depth, mat, at=(0, 0, 0), turn=(0, 0, 0), curvy=False, bevel=.14):
    """A flat outline (x, z) pushed out into a thick, soft-edged shape."""
    c = bpy.data.curves.new('s', 'CURVE')
    c.dimensions, c.fill_mode, c.extrude, c.bevel_depth, c.bevel_resolution = '2D', 'BOTH', depth, bevel, 10
    s = c.splines.new('NURBS' if curvy else 'POLY')
    s.points.add(len(points) - 1)
    for p, (x, z) in zip(s.points, points):
        p.co = (x, z, 0, 1)
    s.use_cyclic_u = True
    s.order_u, s.resolution_u = 3, 24
    o = bpy.data.objects.new('s', c)
    o.location, o.rotation_euler = at, (math.pi / 2 + turn[0], turn[1], turn[2])
    scene.collection.objects.link(o)
    c.materials.append(mat)
    return o


def group_turn(turn):
    pivot = bpy.data.objects.new('p', None)
    scene.collection.objects.link(pivot)
    for o in list(scene.collection.objects):
        if o != pivot and o.parent is None:
            o.parent = pivot
    pivot.rotation_euler = turn


def cleanup():  # a fat little bin, lid popping off, full of bubbles
    green, light = material('#3df0b8', .16, second='#0a9c94'), material('#b8ffe6', .1)
    bpy.ops.mesh.primitive_cone_add(vertices=96, radius1=.78, radius2=.98, depth=1.5, location=(0, 0, -.35))
    v = bpy.context.object.modifiers.new('b', 'BEVEL')
    v.width, v.segments, v.limit_method = .2, 10, 'ANGLE'
    finish(green)
    for x in (-.42, 0, .42):
        y = -math.sqrt(max(0, .9 ** 2 - x * x))
        tube([(x, y - .06, .1), (x * .95, y + .02, -.3), (x * .88, y + .1, -.72)], .065, light)
    for at, r_, c in (((-.38, -.2, .62), .34, '#ff8fc4'), ((.28, -.3, .66), .38, '#ffd36b'), ((0, .25, .78), .36, '#7fd4ff'), ((.62, .1, .5), .25, '#b69bff')):
        ball(at, r_, material(c, .08))
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=1.02, depth=.24, location=(.2, .1, 1.35), rotation=(.18, .3, 0))
    v = bpy.context.object.modifiers.new('b', 'BEVEL')
    v.width, v.segments, v.limit_method = .11, 10, 'ANGLE'
    finish(green)
    ball((.27, .06, 1.55), (.2, .2, .13), light, (.18, .3, 0))


def performance():
    o = slab([(.3, 1.12), (-.74, -.14), (-.08, -.14), (-.3, -1.12), (.74, .2), (.08, .2)], .2, material('#ffe45c', .14, second='#ff7a1a'), bevel=.12)
    bpy.context.view_layer.objects.active = o
    o.select_set(True)
    bpy.ops.object.convert(target='MESH')
    v = o.modifiers.new('r', 'REMESH')  # melts the sharp corners
    v.mode, v.voxel_size, v.use_smooth_shade = 'VOXEL', .025, True
    v = o.modifiers.new('s', 'SMOOTH')
    v.factor, v.iterations = .5, 90
    group_turn((0, .1, .38))


def space():
    ball((0, 0, 0), .92, material('#7fd9ff', .15, second='#3c4dff'))
    for at, r_ in (((-.35, -.8, .32), .15), ((.3, -.84, -.2), .2), ((.42, -.72, .42), .09)):
        ball(at, (r_, .07, r_), material('#2f6bff', .3), (0, 0, at[0]))
    bpy.ops.mesh.primitive_torus_add(major_radius=1.42, minor_radius=.11, major_segments=160, minor_segments=32, rotation=(.38, .36, 0))
    bpy.context.object.scale.z = .55
    finish(material('#ffc24d', .12, second='#ff6fae'))
    ball((-1.1, -.75, .95), .14, material('#ffffff', .1, glow=.3))


def apps():
    for at, c, d, t in (((-.55, .35, .5), '#ff8fc4', '#ff3d7f', -.16), ((.6, .15, .38), '#ffd36b', '#ff8a1f', .14), ((0, -.35, -.5), '#8fb4ff', '#4a4dff', -.05)):
        box(at, (1.12, .5, 1.12), material(c, .15, second=d), .24, (0, t, .22))
    white = material('#ffffff', .1)
    ball((-.12, -.68, -.46), (.2, .08, .2), white)
    ball((.2, -.62, -.46), (.1, .06, .1), white)


def clutter():
    paper = material('#ffffff', .35, .3)
    box((0, .28, -.1), (2.1, .22, 1.5), material('#5ad7ff', .16, second='#1b7dff'), .11)
    box((-.6, .28, .68), (.86, .22, .36), material('#5ad7ff', .16), .1)
    box((-.2, .08, .32), (1.35, .05, 1.3), paper, .02, (0, -.12, 0))
    box((.3, .0, .28), (1.3, .05, 1.2), material('#ffe3f0', .35, .3), .02, (0, .13, 0))
    box((0, -.18, -.28), (2.24, .24, 1.22), material('#9beaff', .14, second='#2f8dff'), .12, (.16, 0, 0))
    group_turn((0, 0, .32))


def protection():
    shape = [(0, 1.2), (.5, .98), (1.0, .95), (1.02, .1), (.72, -.75), (0, -1.3), (-.72, -.75), (-1.02, .1), (-1.0, .95), (-.5, .98)]
    slab(shape, .16, material('#ff9ad5', .14, second='#c026ff'), curvy=True, bevel=.2)
    tube([(-.36, -.5, .0), (-.2, -.52, -.16), (-.1, -.53, -.28), (.05, -.53, -.1), (.42, -.5, .36)], .1, material('#ffffff', .1))
    group_turn((0, 0, .3))


def badge(outline, bright, deep, turn=(-.1, 0, .42)):
    """A thick slab of coloured glass with a glowing heart. `outline` gives the radius for an angle."""
    pts = lambda k: [(k * outline(t) * math.cos(t), k * outline(t) * math.sin(t)) for t in (i * math.tau / 160 for i in range(160))]
    glass = material(bright, .03, 1, glass=.92)
    glass.node_tree.nodes['Principled BSDF'].inputs['IOR'].default_value = 1.3
    slab(pts(1.12), .17, glass, (0, 0, 0), bevel=.13)
    slab(pts(1.02), .05, material(bright, .22, 1, glow=.12, second=deep), (0, .1, 0), bevel=.09)
    return turn


def ngon(n, sharp, tilt=0):
    """A soft polygon with n sides."""
    return lambda t: (abs(math.cos(n * (t + tilt) / 4)) ** sharp + abs(math.sin(n * (t + tilt) / 4)) ** sharp) ** (-1 / sharp) * (1 if n != 4 else .93)


PORCELAIN = lambda: material('#ffffff', .2, 1, soft=.15)


def g_cleanup():
    t = badge(lambda a: 1 + .055 * math.cos(9 * a), '#2df5b0', '#00a37f')
    w, y = PORCELAIN(), -.42
    slab([(-.4, .22), (.4, .22), (.31, -.56), (-.31, -.56)], .07, w, (0, y, 0), bevel=.08)
    slab([(-.52, .42), (.52, .42), (.52, .47), (-.52, .47)], .07, w, (0, y, 0), (0, 0, 0), bevel=.075)
    tube([(-.14, y, .55), (-.13, y, .7), (.13, y, .7), (.14, y, .55)], .055, w)
    for x in (-.15, .15):
        tube([(x, y - .17, .06), (x * .85, y - .17, -.38)], .045, material('#12b98e', .3))
    group_turn(t)


def g_performance():
    t = badge(ngon(3, 2.6, math.pi / 6 + math.pi), '#ffb21f', '#ff4d1a')
    slab([(.17, .78), (-.46, -.06), (-.06, -.06), (-.17, -.66), (.46, .2), (.07, .2)], .1, PORCELAIN(), (0, -.42, -.02), bevel=.075)
    group_turn(t)


def g_space():
    t = badge(lambda a: 1.0, '#39b6ff', '#2238ff')
    w = PORCELAIN()
    ball((0, -.5, 0), (.46, .3, .46), w)
    bpy.ops.mesh.primitive_torus_add(major_radius=.76, minor_radius=.055, major_segments=120, minor_segments=24, rotation=(.42, .42, 0), location=(0, -.55, 0))
    finish(w)
    group_turn(t)


def g_apps():
    t = badge(ngon(4, 5), '#b06bff', '#5a1fff')
    w = PORCELAIN()
    for x, z, k in ((-.33, .33, 0), (.33, .33, 1), (-.33, -.33, 0), (.33, -.33, 0)):
        box((x + .03 * k, -.42, z + .03 * k), (.52, .24, .52), w, .11, (0, .5 * k, 0))
    group_turn(t)


def g_clutter():
    t = badge(lambda a: 1 + .1 * math.cos(4 * a + math.pi), '#ff7ab8', '#e0186f')
    w = PORCELAIN()
    box((-.28, -.36, .3), (.56, .2, .3), w, .09)
    box((0, -.36, .02), (1.16, .2, .78), w, .1)
    box((0, -.52, -.1), (1.2, .16, .6), material('#ffd9ea', .2), .08, (.12, 0, 0))
    group_turn(t)


def g_protection():
    t = badge(lambda a: 1.02 + .05 * math.cos(5 * a - math.pi / 2), '#ff6a5c', '#d4123f')
    slab([(0, .68), (.3, .55), (.6, .52), (.62, .02), (.42, -.45), (0, -.74), (-.42, -.45), (-.62, .02), (-.6, .52), (-.3, .55)], .09, PORCELAIN(), (0, -.42, 0), curvy=True, bevel=.08)
    tube([(-.22, -.62, .02), (-.12, -.62, -.1), (-.05, -.62, -.17), (.04, -.62, -.06), (.25, -.62, .2)], .06, material('#f0304f', .25))
    group_turn(t)


def g_developer():
    t = badge(ngon(6, 6, math.pi / 6), '#28e0e6', '#0077d9')
    w = PORCELAIN()
    for s in (-1, 1):
        tube([(s * .38, -.46, .32), (s * .7, -.46, .02), (s * .7, -.46, -.02), (s * .38, -.46, -.32)], .085, w)
    tube([(-.13, -.46, -.42), (.13, -.46, .42)], .085, w)
    group_turn(t)


def g_xcode():
    t = badge(ngon(5, 4, math.pi / 2), '#5f9bff', '#2a3cff')
    w = PORCELAIN()
    tube([(-.42, -.46, -.5), (.12, -.46, .14)], .1, w)
    box((.2, -.46, .26), (.86, .28, .34), w, .1, (0, .87, 0))
    group_turn(t)


def g_installers():
    t = badge(lambda a: 1 + .045 * math.cos(6 * a), '#ffd021', '#ff8a00')
    w = PORCELAIN()
    tube([(0, -.46, .56), (0, -.46, -.1)], .1, w)
    tube([(-.3, -.46, .14), (-.02, -.46, -.16)], .1, w)
    tube([(.3, -.46, .14), (.02, -.46, -.16)], .1, w)
    tube([(-.5, -.46, -.3), (-.5, -.46, -.54), (.5, -.46, -.54), (.5, -.46, -.3)], .085, w)
    group_turn(t)


LOGO = [(-.6, -.46), (-.42, .4), (-.33, .47), (-.24, .4), (-.05, -.08), (.05, -.08), (.24, .4), (.33, .47), (.42, .4), (.6, -.46)]


def ramp(mat, stops, axis='X', glow=0):
    """Colours a material along one axis of the object, and lets it shine."""
    n, link = mat.node_tree.nodes, mat.node_tree.links
    co, sep, ramp = n.new('ShaderNodeTexCoord'), n.new('ShaderNodeSeparateXYZ'), n.new('ShaderNodeValToRGB')
    for i, c in enumerate(stops):
        e = ramp.color_ramp.elements[i] if i < 2 else ramp.color_ramp.elements.new(1)
        e.position = i / (len(stops) - 1)
        e.color = rgb(c)
    link.new(co.outputs['Generated'], sep.inputs[0])
    link.new(sep.outputs[axis], ramp.inputs[0])
    for k in ('Base Color', 'Emission Color'):
        link.new(ramp.outputs[0], n['Principled BSDF'].inputs[k])
    n['Principled BSDF'].inputs['Emission Strength'].default_value = glow
    return mat


def letter(at, k, stops, glow, thick=.16):
    put = lambda x, z: (at[0] + x * k, at[1], at[2] + z * k)
    mat = ramp(material('#ffffff', .14, 1), stops, glow=glow)
    parts = [tube([put(x, z) for x, z in LOGO], thick * k, mat)]
    parts += [ball(put(*LOGO[i]), thick * k * .995, mat) for i in (0, -1)]  # round feet
    bpy.ops.object.select_all(action='DESELECT')
    for o in parts:
        o.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.convert(target='MESH')
    bpy.ops.object.join()  # one object, so the colour runs across all of it


def wallpaper(w=1200, h=720):
    """Night hills with a soft light behind the letter."""
    import numpy as np
    x, z = np.meshgrid(np.linspace(-1, 1, w), np.linspace(-1, 1, h))
    mix = lambda a, b, t: a + (b - a) * t[..., None]
    deep, warm, bright = (np.array(rgb(c)[:3]) for c in ('#080605', '#7a2c04', '#ff8a1f'))
    c = mix(deep, warm, np.clip(.5 * np.exp(-((x * 1.1) ** 2 + (z - .05) ** 2) * 2.2), 0, 1))
    for base, amp, f, p, t in ((-.12, .3, 2.1, 1.1, .5), (-.42, .22, 2.9, 3.4, .85), (-.74, .16, 2.3, .4, 1)):
        d = base + amp * np.sin(f * x + p) - z
        c = np.where((d > 0)[..., None], mix(warm * .55 * t + deep * (1 - t), deep, np.clip(d * 1.7, 0, 1)), c)
        c += bright * (np.exp(-np.abs(d) * 55) * .55 * t)[..., None]
    im = bpy.data.images.new('wall', w, h, float_buffer=True)
    im.colorspace_settings.name = 'Linear Rec.709'
    im.pixels = np.dstack([c, np.ones((h, w))]).astype('f').ravel()
    im.pack()
    return im


def mac():
    metal = material('#6d6864', .26, .6, second='#2b2826')
    metal.node_tree.nodes['Principled BSDF'].inputs['Metallic'].default_value = .85
    box((0, 0, .3), (2.5, .1, 1.66), metal, .06)
    box((0, -.05, .4), (2.42, .03, 1.4), material('#050404', .08), .05)
    m = material('#000000', .12, 1, glow=1)
    n = m.node_tree.nodes
    t = n.new('ShaderNodeTexImage')
    t.image = wallpaper()
    m.node_tree.links.new(t.outputs[0], n['Principled BSDF'].inputs['Emission Color'])
    bpy.ops.mesh.primitive_plane_add(size=1, location=(0, -.068, .4), rotation=(math.pi / 2, 0, 0))
    bpy.context.object.scale = (2.28, 1.28, 1)
    finish(m)
    letter((0, -.16, .43), .62, ['#ffc23d', '#ff8a1f', '#ff5a1f'], .7)
    box((0, .12, -.72), (.56, .06, .62), metal, .03, (-.16, 0, 0))
    box((0, .0, -1.02), (1.0, .6, .05), metal, .024)
    group_turn((0, 0, -.42))
    halo = ramp(material('#ffffff', .2, 0), ['#ffffff', '#fff1d6', '#ffffff'], glow=.6)
    bpy.ops.mesh.primitive_torus_add(major_radius=1.72, minor_radius=.016, major_segments=240, minor_segments=20, location=(0, 0, .12), rotation=(.2, -.2, 0))
    finish(halo)


def hero():
    """Mojo in front of the Mac he looks after."""
    mac()
    before = set(scene.collection.objects)
    mojo('party')
    pivot = bpy.data.objects.new('m', None)
    scene.collection.objects.link(pivot)
    for o in set(scene.collection.objects) - before - {pivot}:
        o.parent = pivot
    pivot.scale, pivot.location, pivot.rotation_euler = (.37,) * 3, (.96, -1.25, -.72), (0, 0, -.22)


def disk():
    body = material('#cfcdf2', .25, .8, second='#7d78c4')
    box((0, 0, -.1), (2.0, 1.5, .62), body, .24)
    box((0, 0, .24), (1.7, 1.2, .06), material('#e9e8ff', .2, 1), .03)
    box((.0, -.76, -.16), (1.3, .05, .1), material('#2a2450', .2), .045)
    ball((.76, -.75, -.16), (.05, .03, .05), material('#9dffcf', .2, glow=1.4))
    group_turn((.42, 0, .5))


def logo():
    k = 1.5
    letter((0, 0, .1), k, ['#ffc23d', '#ff8a1f', '#ff5a1f'], .25, .18)


# ---- Toys: the picture of each page. They stand by themselves and can turn. ----
def t_cleanup():  # a bin with its lid popping up over a ball of paper
    green, light = material('#35d796', .2, second='#0b7f55'), material('#d9ffe9', .22)
    bpy.ops.mesh.primitive_cone_add(vertices=96, radius1=.74, radius2=.94, depth=1.5, location=(0, 0, -.42))
    v = bpy.context.object.modifiers.new('b', 'BEVEL')
    v.width, v.segments, v.limit_method = .2, 10, 'ANGLE'
    finish(green)
    for i in range(10):
        a = i * math.tau / 10
        at = lambda r_, z: (r_ * math.cos(a), r_ * math.sin(a), z)
        tube([at(.9, .02), at(.85, -.36), at(.78, -.86)], .05, light)
    paper = material('#fffaf0', .6, .1)
    ball((-.2, -.12, .5), .44, paper)
    ball((.34, .1, .46), .36, material('#ffb03a', .3))
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=1.0, depth=.24, location=(.16, .06, 1.08), rotation=(.1, .32, 0))
    v = bpy.context.object.modifiers.new('b', 'BEVEL')
    v.width, v.segments, v.limit_method = .11, 10, 'ANGLE'
    finish(green)
    ball((.23, .04, 1.27), (.2, .2, .13), light, (.1, .32, 0))


SHIELD = [(0, 1.15), (.5, .95), (1.0, .9), (1.02, .1), (.72, -.75), (0, -1.28), (-.72, -.75), (-1.02, .1), (-1.0, .9), (-.5, .95)]


def t_protect():  # a pearl shield with a mango heart
    slab(SHIELD, .15, material('#f6f1ea', .2, second='#a59a8b'), curvy=True, bevel=.2)
    small = [(x * .68, z * .68 + .02) for x, z in SHIELD]
    slab(small, .1, material('#ffa63a', .18, second='#ee5a10'), (0, -.24, 0), curvy=True, bevel=.1)
    tube([(-.3, -.5, .02), (-.16, -.52, -.14), (-.08, -.53, -.24), (.05, -.53, -.06), (.36, -.5, .32)], .09, material('#ffffff', .15))


def t_performance():  # a little rocket
    white, red = material('#fffaf5', .2, soft=.1, second='#e0d3c8'), material('#ff6a45', .18, second='#d4320f')
    ball((0, 0, .12), (.56, .56, 1.12), white)
    ball((0, 0, .86), (.36, .36, .46), red)
    ball((0, -.47, .3), (.27, .13, .27), red)
    ball((0, -.54, .3), (.18, .1, .18), material('#173a4c', .05))
    for i in range(3):
        a = i * math.tau / 3 + math.pi / 2 + .5
        o = slab([(.34, .1), (.86, -.42), (.9, -.92), (.4, -.62)], .05, red, (0, 0, 0), bevel=.08)
        o.rotation_euler = (math.pi / 2, 0, a)
    ball((0, 0, -1.08), (.27, .27, .42), material('#ff8a1f', .4, 0, glow=.7))
    ball((0, 0, -1.04), (.16, .16, .27), material('#ffe07a', .4, 0, glow=1.0))
    group_turn((0, .5, 0))


def t_apps():  # four blocks, one jumping out
    for x, z, a, b in ((-.52, -.55, '#ffd34d', '#d99200'), (.52, -.55, '#fff3cf', '#e0c98f'), (-.52, .48, '#fff3cf', '#e0c98f'), (.62, .66, '#ff9d2e', '#e85c0c')):
        jump = x > 0 and z > 0
        box((x, 0, z), (.92, .8, .92), material(a, .18, second=b), .24, (0, .28 if jump else 0, 0))
    ball((.62, -.42, .66), (.2, .09, .2), material('#ffffff', .15))


def t_clutter():  # a leaning pile of photos
    pink = [('#ffd0e0', '#f28cb0'), ('#ff8fb8', '#d9437c'), ('#ffffff', '#f3dbe4')]
    for i, (a, b) in enumerate(pink):
        box((-.24 + i * .24, .34 - i * .3, .24 - i * .2), (1.56, .16, 1.56), material(a, .22, second=b), .2, (0, -.2 + i * .17, 0))
    y = -.4
    slab([(-.4, .28), (.86, .28), (.86, -.62), (-.4, -.62)], .015, material('#ff5f97', .2, second='#ffb36b'), (.0, y, 0), (0, .14, 0), bevel=.05)
    slab([(-.36, -.6), (.02, -.08), (.26, -.36), (.48, -.18), (.82, -.6)], .015, material('#8a1f4d', .3), (0, y - .07, 0), (0, .14, 0), bevel=.035)
    ball((.58, y - .08, .04), (.12, .04, .12), material('#fff2c4', .3))


def t_dev():  # a small laptop, awake
    body = material('#4fd3d8', .2, second='#0a7f8a')
    box((0, .3, .34), (2.1, .17, 1.5), body, .18, (-.16, 0, 0))
    box((0, .19, .36), (1.8, .06, 1.2), material('#062a30', .1), .1, (-.16, 0, 0))
    glow = material('#ffb03a', .3, 0, glow=.8)
    tube([(-.52, .13, .64), (-.2, .12, .4), (-.52, .06, .14)], .065, glow)
    tube([(.02, .06, .13), (.44, .06, .13)], .065, material('#ffffff', .3, 0, glow=.5))
    box((0, -.38, -.56), (2.2, 1.3, .2), body, .17, (.06, 0, 0))
    for z in range(3):
        box((0, -.12 - z * .26, -.44 - z * .016), (1.6, .16, .05), material('#c9f6f7', .3), .05, (.06, 0, 0))


# Things that pile up on a Mac, for the website.
def w_box():  # an installer nobody needs any more
    card, tape = material('#e0a86a', .55, .1, second='#b87a3e'), material('#fff0d6', .35, .3)
    box((0, 0, -.1), (1.9, 1.5, 1.5), card, .1)
    box((0, 0, .66), (.34, 1.53, .03), tape, .01)
    box((0, -.765, .42), (.34, .03, .5), tape, .01)
    slab([(-.16, .34), (.16, .34), (.16, .02), (.42, .02), (0, -.42), (-.42, .02), (-.16, .02)], .01, material('#7a4417', .4), (.0, -.79, -.36), bevel=.04)
    group_turn((.22, .06, .5))


def w_folder():  # too full to close
    back, front = material('#2f7de0', .25, second='#1556ad'), material('#62a8ff', .22, second='#2f7de0')
    slab([(-1.1, .78), (-.3, .78), (-.12, .58), (1.1, .58), (1.1, -.8), (-1.1, -.8)], .05, back, (0, .3, .1), bevel=.09)
    for i, (x, t, c) in enumerate(((-.3, .1, '#fffaf0'), (.32, -.12, '#ffe7b8'), (.02, .03, '#ffffff'))):
        box((x, .16 - i * .1, .42), (1.3, .04, 1.3), material(c, .6, .1), .04, (0, t, 0))
    slab([(-1.1, .42), (1.1, .42), (1.1, -.8), (-1.1, -.8)], .06, front, (0, -.24, .02), (.16, 0, 0), bevel=.1)
    group_turn((.08, 0, .32))


def w_film():  # a video as big as all the rest
    dark, white = material('#2c2622', .25, second='#15110f'), material('#fff6ea', .25)
    box((0, 0, -.34), (2.2, .3, 1.4), dark, .12)
    for i in range(4):
        slab([(-.98 + i * .55, .15), (-.74 + i * .55, .15), (-.86 + i * .55, -.15), (-1.1 + i * .55 + .01, -.15)], .01, white, (0, -.17, .6), bevel=.02)
    box((.04, 0, .92), (2.2, .3, .34), dark, .1, (0, -.2, 0))
    for i in range(4):
        slab([(-.9 + i * .55, .13), (-.66 + i * .55, .13), (-.78 + i * .55, -.13), (-1.02 + i * .55, -.13)], .01, white, (.04, -.17, .92), (0, -.2, 0), bevel=.02)
    slab([(-.2, .32), (.36, 0), (-.2, -.32)], .03, material('#ff6a45', .2, second='#e0390f'), (0, -.2, -.42), bevel=.1)
    group_turn((.05, 0, .34))


def w_weight():  # node_modules
    iron = material('#4a4440', .35, .7, second='#1d1917')
    ball((0, 0, -.42), (.98, .9, .86), iron)
    tube([(-.5, 0, .12), (-.66, 0, .86), (-.3, 0, 1.22), (.3, 0, 1.22), (.66, 0, .86), (.5, 0, .12)], .19, iron)
    ball((0, -.72, -.4), (.5, .24, .5), material('#ffa63a', .25, second='#ee5a10'))
    tube([(-.2, -.95, -.56), (-.2, -.96, -.26)], .05, material('#ffffff', .2))
    tube([(-.2, -.96, -.26), (.18, -.96, -.56)], .05, material('#ffffff', .2))
    tube([(.18, -.95, -.56), (.18, -.96, -.26)], .05, material('#ffffff', .2))
    group_turn((.1, .08, .3))


def w_pad():  # a game nobody opened for a year
    body = material('#8d6bff', .2, second='#5a35d6')
    box((0, 0, .1), (1.7, .5, .9), body, .24)
    for s in (-1, 1):
        ball((s * .86, 0, -.2), (.5, .36, .72), body, (0, s * -.35, 0))
    white = material('#fff6ea', .2)
    box((-.56, -.3, .2), (.46, .12, .15), white, .05)
    box((-.56, -.3, .2), (.15, .12, .46), white, .05)
    for x, z, c in ((.56, .38, '#ffd34d'), (.56, .02, '#ff6a45'), (.38, .2, '#35d796'), (.74, .2, '#62c8ff')):
        ball((x, -.3, z), (.095, .08, .095), material(c, .2))
    group_turn((.25, .12, .24))


def w_mug():  # the first thing of the day
    cup, band = material('#fff6ea', .18, second='#e6d6c4'), material('#ff8a1f', .2)
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=.78, depth=1.5, location=(0, 0, -.2))
    v = bpy.context.object.modifiers.new('b', 'BEVEL')
    v.width, v.segments, v.limit_method = .12, 10, 'ANGLE'
    finish(cup)
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=.795, depth=.3, location=(0, 0, -.36))
    finish(band)
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=.64, depth=.04, location=(0, 0, .555))
    finish(material('#6b3413', .1))
    bpy.ops.mesh.primitive_torus_add(location=(0, 0, .56), major_radius=.7, minor_radius=.075, major_segments=96, minor_segments=24)
    finish(cup)
    tube([(.7, 0, .28), (1.2, 0, .3), (1.24, 0, -.5), (.7, 0, -.56)], .11, cup)
    group_turn((.38, 0, .5 - .9))


def w_note():  # a reminder of something long done
    box((0, 0, 0), (1.7, .1, 1.7), material('#ffd84d', .45, .2, second='#f5b81e'), .04, (0, .08, 0))
    ink = material('#7a4a08', .4, .2)
    for z, w in ((.42, .5), (.1, .56), (-.22, .3)):
        tube([(-.55, -.08, z), (-.55 + w, -.08, z + .03), (-.55 + 2 * w, -.08, z - .02)], .04, ink)
    ball((.02, -.16, .8), (.16, .16, .16), material('#ff5f45', .15))
    group_turn((.12, .1, .22))


def w_roll():  # a log that never ends
    paper, ink = material('#fffaf0', .5, .1, second='#eadfce'), material('#b9a994', .5, .1)
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=.5, depth=1.5, location=(0, .1, .72), rotation=(0, math.pi / 2, 0))
    finish(paper)
    bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=.2, depth=1.56, location=(0, .1, .72), rotation=(0, math.pi / 2, 0))
    finish(material('#c98b4e', .5, .1))
    box((0, -.38, -.34), (1.5, .04, 2.1), paper, .018, (-.04, 0, 0))
    for i in range(6):
        box((-.18 + (i % 3) * .05, -.43, .34 - i * .27), (.92 - (i % 3) * .2, .02, .07), ink if i != 3 else material('#ff6a45', .4), .01, (-.04, 0, 0))
    group_turn((.1, -.06, .36))


def w_photo():  # one of twenty
    box((0, 0, 0), (1.7, .1, 2.0), material('#ffffff', .3, .5, second='#eee3d8'), .05)
    box((0, -.06, .18), (1.4, .03, 1.3), material('#ff9d5c', .3, second='#ff5f97'), .02)
    slab([(-.66, -.42), (-.24, .16), (.04, -.12), (.32, .12), (.66, -.42)], .01, material('#7a1f52', .3), (0, -.1, .0), bevel=.02)
    ball((.34, -.09, .52), (.15, .04, .15), material('#fff2c4', .3))
    group_turn((.06, .1, .26))


def w_bulb():  # a server left on all night
    glass = material('#ffd34d', .12, 1, glow=.55, second='#ffae1f')
    ball((0, 0, .34), (.84, .84, .86), glass)
    bpy.ops.mesh.primitive_cone_add(vertices=96, radius1=.4, radius2=.66, depth=.5, location=(0, 0, -.44))
    finish(glass)
    metal = material('#b7aa9c', .25, .6, second='#75685c')
    for z in (-.7, -.86, -1.02):
        bpy.ops.mesh.primitive_torus_add(location=(0, 0, z), major_radius=.33, minor_radius=.1, major_segments=96, minor_segments=24)
        finish(metal)
    ball((0, 0, -1.16), (.22, .22, .12), material('#2c2622', .3))
    tube([(-.22, -.76, .1), (-.18, -.84, .42), (0, -.86, .2), (.18, -.84, .42), (.22, -.76, .1)], .05, material('#ffffff', .2, glow=1))
    group_turn((.1, .3, 0))


def w_disk():  # nobody knows what is on it
    body = material('#3a332e', .3, second='#1b1613')
    slab([(-.95, .98), (.74, .98), (.98, .74), (.98, -.98), (-.95, -.98)], .07, body, bevel=.06)
    box((.0, -.14, -.42), (1.4, .04, .92), material('#fff6ea', .4, .2), .03)
    box((-.06, -.14, .64), (1.0, .05, .6), material('#cfc4b8', .2, .8), .04)
    box((.2, -.18, .64), (.2, .03, .4), body, .02)
    for z in (-.24, -.46):
        box((-.1, -.17, z), (.9, .02, .06), material('#ff8a1f', .4), .01)
    group_turn((.08, -.12, .28))


def w_sun():
    gold = material('#ffc233', .2, glow=.25, second='#ff9d1f')
    ball((0, 0, 0), .82, gold)
    for i in range(10):
        a = i * math.tau / 10
        tube([(1.06 * math.cos(a), 0, 1.06 * math.sin(a)), (1.18 * math.cos(a), 0, 1.18 * math.sin(a)), (1.32 * math.cos(a), 0, 1.32 * math.sin(a))], .11, gold)
    dark = material('#5b2a05', .2)
    for s in (-1, 1):
        ball((s * .27, -.77, .12), (.07, .04, .11), dark)
    tube([(-.2, -.8, -.14), (-.08, -.82, -.26), (.08, -.82, -.26), (.2, -.8, -.14)], .035, dark)


def w_moon():
    out = [(math.cos(a) * 1.15, math.sin(a) * 1.15) for a in [math.radians(d) for d in range(60, 301, 12)]]
    inner = [(.56 + math.cos(a) * .82, math.sin(a) * .82) for a in [math.radians(d) for d in range(264, 95, -12)]]
    slab(out + inner, .16, material('#fff1c9', .25, second='#f0c46a'), (.2, 0, 0), curvy=True, bevel=.12)
    dark = material('#5b3a12', .3)
    tube([(-.62, -.3, .16), (-.54, -.32, .08), (-.4, -.32, .08), (-.32, -.3, .16)], .032, dark)
    ball((-.36, -.28, -.18), (.05, .04, .06), dark)


if name.startswith('mojo'):
    mojo(name[5:] or 'happy')
elif name.startswith(('t-', 'w-')):
    globals()[name.replace('-', '_')]()
else:
    {'hero': hero, 'mac': mac, 'disk': disk, 'logo': logo, 'g-xcode': g_xcode, 'g-installers': g_installers, 'g-cleanup': g_cleanup, 'g-performance': g_performance, 'g-space': g_space, 'g-apps': g_apps, 'g-clutter': g_clutter, 'g-protection': g_protection, 'g-developer': g_developer, 'cleanup': cleanup, 'performance': performance, 'space': space, 'apps': apps, 'clutter': clutter, 'protection': protection}[name]()

lamp((-3.2, -3.6, 4.4), 3, 300 if name.startswith('mojo') else 420)
warm = name in ('hero', 'mac', 'logo') or name.startswith(('mojo', 't-', 'w-'))  # white light, so the orange stays orange
side = lamp((4, -2.4, 1.2), 2.4, 170, '#ffe2c4' if warm else '#ff9ed0')
side.visible_glossy = False  # else flat glass mirrors a hard square
lamp((0, 4, 2.6), 4, 520, '#ffd3a8' if warm else '#9f7bff')
floor = lamp((0, -2.5, -3.6), 3, 70, '#ffb066' if warm else '#5fd8ff')
floor.visible_glossy = not name.startswith(('mojo', 'hero'))
world = bpy.data.worlds.new('w')
scene.world = world
world.use_nodes = True
world.node_tree.nodes['Background'].inputs[0].default_value = rgb('#efe6dd' if warm else '#c9b8ff')
world.node_tree.nodes['Background'].inputs[1].default_value = .45

cam = bpy.data.cameras.new('cam')
cam.lens = 85
eye = bpy.data.objects.new('cam', cam)
eye.location = (0, -9.9 if name.startswith('mojo') else -9.4, 1.3)
eye.rotation_euler = (Vector((0, 0, .14)) - eye.location).to_track_quat('-Z', 'Y').to_euler()
scene.collection.objects.link(eye)
scene.camera = eye

r = scene.render
r.engine, r.film_transparent = 'CYCLES', True
r.resolution_x = r.resolution_y = px
r.threads_mode, r.threads = 'FIXED', 6
r.image_settings.file_format, r.image_settings.color_mode = 'PNG', 'RGBA'
scene.view_settings.view_transform = 'Standard'
scene.cycles.samples, scene.cycles.use_denoising = samples, True
scene.cycles.film_transparent_glass = True
r.filepath = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'out', name + '.png')
if len(sys.argv) > 4:  # turning: that many pictures from one side to the other
    scene.cycles.use_persistent_data, frames, whole = True, int(sys.argv[4]), r.filepath[:-4]
    spin = bpy.data.objects.new('spin', None)
    scene.collection.objects.link(spin)
    for o in scene.collection.objects:
        if o != spin and o.parent is None and o.type not in ('LIGHT', 'CAMERA'):
            o.parent = spin
    for f in range(frames):
        k = -math.cos(math.pi * f / (frames - 1))  # slower at both ends
        spin.rotation_euler, spin.location.z = (.1, .05 * k, .3 + .62 * k), .07 * (1 - k * k)
        r.filepath = f'{whole}-{f:02}.png'
        bpy.ops.render.render(write_still=True)
else:
    if name.startswith('t-'):
        group_turn((.1, 0, .3))
    bpy.ops.render.render(write_still=True)
