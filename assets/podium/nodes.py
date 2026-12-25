"""Shader graphs written as arithmetic, for this folder's Blender scripts.

`Graph(tree)` hands out values that can be added, multiplied and mixed; every
operation places the shader node that does it.
"""
import bpy


class Value:
    def __init__(self, graph, socket):
        self.graph, self.socket = graph, socket

    def _math(self, operation, other=None, third=None, swap=False):
        a, b = (other, self) if swap else (self, other)
        return self.graph.math(operation, a, b, third)

    def __add__(self, o): return self._math("ADD", o)
    def __radd__(self, o): return self._math("ADD", o)
    def __sub__(self, o): return self._math("SUBTRACT", o)
    def __rsub__(self, o): return self._math("SUBTRACT", o, swap=True)
    def __mul__(self, o): return self._math("MULTIPLY", o)
    def __rmul__(self, o): return self._math("MULTIPLY", o)
    def __truediv__(self, o): return self._math("DIVIDE", o)
    def __pow__(self, o): return self._math("POWER", o)
    def max(self, o): return self._math("MAXIMUM", o)
    def min(self, o): return self._math("MINIMUM", o)
    def abs(self): return self._math("ABSOLUTE")
    def clamp(self): return self.max(0.0).min(1.0)

    def ramp(self, low, high):
        """0 at `low`, 1 at `high`, smooth in between; either may be the larger."""
        node = self.graph.tree.nodes.new("ShaderNodeMapRange")
        node.interpolation_type = "SMOOTHSTEP"
        flip = low > high
        lo, hi = (high, low) if flip else (low, high)
        self.graph.join(self, node.inputs["Value"])
        node.inputs["From Min"].default_value, node.inputs["From Max"].default_value = lo, hi
        value = Value(self.graph, node.outputs["Result"])
        return 1.0 - value if flip else value


class Vector:
    def __init__(self, graph, socket):
        self.graph, self.socket = graph, socket

    def _math(self, operation, other):
        node = self.graph.tree.nodes.new("ShaderNodeVectorMath")
        node.operation = operation
        self.graph.join(self, node.inputs[0])
        if operation == "SCALE":
            self.graph.join(other, node.inputs["Scale"])
        elif other is not None:
            self.graph.join(other, node.inputs[1])
        return node

    def __add__(self, o): return Vector(self.graph, self._math("ADD", o).outputs[0])
    def __sub__(self, o): return Vector(self.graph, self._math("SUBTRACT", o).outputs[0])
    def __mul__(self, o):
        kind = "MULTIPLY" if isinstance(o, (Vector, tuple)) else "SCALE"
        return Vector(self.graph, self._math(kind, o).outputs[0])
    def dot(self, o): return Value(self.graph, self._math("DOT_PRODUCT", o).outputs["Value"])
    def length(self): return Value(self.graph, self._math("LENGTH", None).outputs["Value"])
    def unit(self): return Vector(self.graph, self._math("NORMALIZE", None).outputs[0])

    def parts(self):
        node = self.graph.tree.nodes.new("ShaderNodeSeparateXYZ")
        self.graph.join(self, node.inputs[0])
        return tuple(Value(self.graph, out) for out in node.outputs)


class Graph:
    def __init__(self, tree):
        self.tree = tree

    def join(self, value, socket):
        if isinstance(value, (Value, Vector)):
            self.tree.links.new(value.socket, socket)
        elif value is not None:
            if isinstance(value, tuple) and len(value) == 3 and len(socket.default_value) == 4:
                value = (*value, 1.0)
            socket.default_value = value

    def math(self, operation, a, b=None, c=None):
        node = self.tree.nodes.new("ShaderNodeMath")
        node.operation = operation
        for socket, value in zip(node.inputs, (a, b, c)):
            self.join(value, socket)
        return Value(self, node.outputs[0])

    def out(self, node, name):
        socket = node.outputs[name]
        return (Vector if socket.type in ("VECTOR", "RGBA") else Value)(self, socket)

    def node(self, kind, **settings):
        node = self.tree.nodes.new(kind)
        for key, value in settings.items():
            setattr(node, key, value)
        return node

    def vector(self, x, y, z=0.0):
        node = self.tree.nodes.new("ShaderNodeCombineXYZ")
        for socket, value in zip(node.inputs, (x, y, z)):
            self.join(value, socket)
        return Vector(self, node.outputs[0])

    def noise(self, at, scale, detail=6.0, roughness=0.5, kind="FBM", lacunarity=2.0, distortion=0.0,
              colour=False, raw=False, offset=None, gain=None):
        """Fractal noise. About 0 to 1 with 0.5 in the middle, or about -1 to 1 when `raw`."""
        node = self.node("ShaderNodeTexNoise", noise_dimensions="3D", noise_type=kind)
        if hasattr(node, "normalize"):
            node.normalize = not raw
        self.join(at, node.inputs["Vector"])
        for name, value in (("Scale", scale), ("Detail", detail), ("Roughness", roughness),
                            ("Lacunarity", lacunarity), ("Distortion", distortion), ("Offset", offset), ("Gain", gain)):
            if value is not None and name in node.inputs:
                self.join(value, node.inputs[name])
        return Vector(self, node.outputs["Color"]) if colour else Value(self, node.outputs[0])

    def cells(self, at, scale, feature="F1", randomness=1.0, output="Distance"):
        node = self.node("ShaderNodeTexVoronoi", feature=feature)
        self.join(at, node.inputs["Vector"])
        self.join(scale, node.inputs["Scale"])
        self.join(randomness, node.inputs["Randomness"])
        return self.out(node, output)

    def mix(self, amount, a, b):
        """Colours mixed: `a` at 0, `b` at 1."""
        node = self.node("ShaderNodeMix", data_type="RGBA", clamp_factor=True)
        self.join(amount, node.inputs[0])
        sockets = [s for s in node.inputs if s.type == "RGBA"]
        self.join(a, sockets[0])
        self.join(b, sockets[1])
        return Vector(self, next(s for s in node.outputs if s.type == "RGBA"))

    def bump(self, height, strength=1.0, distance=1.0, normal=None):
        node = self.node("ShaderNodeBump")
        self.join(strength, node.inputs["Strength"])
        self.join(distance, node.inputs["Distance"])
        self.join(height, node.inputs["Height"])
        if normal is not None:
            self.join(normal, node.inputs["Normal"])
        return Vector(self, node.outputs[0])


def material(name):
    """A fresh material: its graph and the shader's inputs."""
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    tree = made.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    return made, Graph(tree), shader


def sky(scene, light):
    """An even light from all round, or none."""
    scene.world = bpy.data.worlds.new("sky")
    scene.world.color = (light,) * 3
    if scene.world.node_tree:
        for node in scene.world.node_tree.nodes:
            if node.type == "BACKGROUND":
                node.inputs["Color"].default_value = (light, light, light, 1)
                node.inputs["Strength"].default_value = 1.0


def gpu(scene, samples):
    """Cycles on the graphics card when there is one."""
    scene.render.engine = "CYCLES"
    preferences = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA", "HIP", "METAL", "ONEAPI"):
        try:
            preferences.compute_device_type = kind
        except TypeError:
            continue
        preferences.get_devices()
        found = [d for d in preferences.devices if d.type == kind]
        if found:
            for device in preferences.devices:
                device.use = device.type == kind
            scene.cycles.device = "GPU"
            break
    scene.cycles.samples = samples
