import ctypes, subprocess, sys
cg = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
cf = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
cg.CGWindowListCopyWindowInfo.restype = ctypes.c_void_p
cg.CGWindowListCopyWindowInfo.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
cg.CGWindowListCreateImage.restype = ctypes.c_void_p
cg.CGWindowListCreateImage.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_uint32]
cf.CFArrayGetCount.restype = ctypes.c_long
cf.CFArrayGetCount.argtypes = [ctypes.c_void_p]
cf.CFArrayGetValueAtIndex.restype = ctypes.c_void_p
cf.CFArrayGetValueAtIndex.argtypes = [ctypes.c_void_p, ctypes.c_long]
cf.CFDictionaryGetValue.restype = ctypes.c_void_p
cf.CFDictionaryGetValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
cf.CFNumberGetValue.restype = ctypes.c_bool
cf.CFNumberGetValue.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p]
cf.CFStringGetCString.restype = ctypes.c_bool
cf.CFStringGetCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_long, ctypes.c_uint32]
cf.CFStringCreateWithCString.restype = ctypes.c_void_p
cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
cf.CFDataCreateMutable.restype = ctypes.c_void_p
cf.CFDataCreateMutable.argtypes = [ctypes.c_void_p, ctypes.c_long]
cf.CFDataGetLength.restype = ctypes.c_long
cf.CFDataGetLength.argtypes = [ctypes.c_void_p]
cf.CFDataGetBytePtr.restype = ctypes.c_void_p
cf.CFDataGetBytePtr.argtypes = [ctypes.c_void_p]
imageio = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/ImageIO.framework/ImageIO')
UTType = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/UniformTypeIdentifiers.framework/UniformTypeIdentifiers')
imageio.CGImageDestinationCreateWithData.restype = ctypes.c_void_p
imageio.CGImageDestinationCreateWithData.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_long, ctypes.c_void_p]
imageio.CGImageDestinationAddImage.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
imageio.CGImageDestinationFinalize.restype = ctypes.c_bool
imageio.CGImageDestinationFinalize.argtypes = [ctypes.c_void_p]
imageio.UTTypePNG.restype = ctypes.c_void_p
imageio.UTTypePNG.argtypes = []
def png_type():
    return imageio.UTTypePNG()
def CGImageDestinationCreateWithData(data, kind, count, options):
    return imageio.CGImageDestinationCreateWithData(data, kind, count, options)
def CGImageDestinationAddImage(destination, image, properties):
    imageio.CGImageDestinationAddImage(destination, image, properties)
def CGImageDestinationFinalize(destination):
    return imageio.CGImageDestinationFinalize(destination)
kUTTypePNG = None
UTF8 = 0x08000100
def key(name):
    return cf.CFStringCreateWithCString(None, name.encode(), UTF8)
def text(ref):
    if not ref:
        return ''
    buf = ctypes.create_string_buffer(512)
    cf.CFStringGetCString(ref, buf, 512, UTF8)
    return buf.value.decode('utf-8', 'replace')
def num(ref):
    value = ctypes.c_double()
    if ref and cf.CFNumberGetValue(ref, 13, ctypes.byref(value)):
        return value.value
    return 0
def list_windows():
    windows = cg.CGWindowListCopyWindowInfo(16 | 1, 0)
    for i in range(cf.CFArrayGetCount(windows)):
        window = cf.CFArrayGetValueAtIndex(windows, i)
        owner = text(cf.CFDictionaryGetValue(window, key('kCGWindowOwnerName')))
        title = text(cf.CFDictionaryGetValue(window, key('kCGWindowName')))
        print(owner, '|', title)

def find(owner_hint, title_hint):
    windows = cg.CGWindowListCopyWindowInfo(16 | 1, 0)
    for i in range(cf.CFArrayGetCount(windows)):
        window = cf.CFArrayGetValueAtIndex(windows, i)
        owner = text(cf.CFDictionaryGetValue(window, key('kCGWindowOwnerName')))
        title = text(cf.CFDictionaryGetValue(window, key('kCGWindowName')))
        if owner_hint.lower() in owner.lower() and title_hint.lower() in title.lower():
            ident = ctypes.c_int()
            cf.CFNumberGetValue(cf.CFDictionaryGetValue(window, key('kCGWindowNumber')), 9, ctypes.byref(ident))
            bounds = cf.CFDictionaryGetValue(window, key('kCGWindowBounds'))
            rect = {k: num(cf.CFDictionaryGetValue(bounds, key(k))) for k in ('X', 'Y', 'Width', 'Height')}
            return ident.value, rect
    return None, None
def grab(ident, path):
    image = cg.CGWindowListCreateImage(None, 1 << 3, ident, 1 << 0)
    if not image:
        return False
    data = cf.CFDataCreateMutable(None, 0)
    destination = CGImageDestinationCreateWithData(data, png_type(), 1, None)
    CGImageDestinationAddImage(destination, image, None)
    if not CGImageDestinationFinalize(destination):
        return False
    size = cf.CFDataGetLength(data)
    raw = ctypes.string_at(cf.CFDataGetBytePtr(data), size)
    open(path, 'wb').write(raw)
    return True
if __name__ == '__main__':
    if sys.argv[1] == '--list':
        list_windows()
        raise SystemExit
    owner, title, path = sys.argv[1], sys.argv[2], sys.argv[3]
    ident, rect = find(owner, title)
    print(ident, rect)
    if ident is not None:
        print('captured' if grab(ident, path) else 'capture failed')
