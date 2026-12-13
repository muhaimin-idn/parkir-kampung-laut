import ctypes
cg = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
cf = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
cf.CFStringCreateWithCString.restype = ctypes.c_void_p
cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
cg.CGWindowListCopyWindowInfo.restype = ctypes.c_void_p
cg.CGWindowListCopyWindowInfo.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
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
UTF8 = 0x08000100
def key(name):
    return cf.CFStringCreateWithCString(None, name.encode(), UTF8)
def text(ref):
    if not ref:
        return ''
    buf = ctypes.create_string_buffer(512)
    cf.CFStringGetCString(ref, buf, 512, UTF8)
    return buf.value.decode('utf-8', 'replace')
def number(ref):
    value = ctypes.c_double()
    if ref and cf.CFNumberGetValue(ref, 13, ctypes.byref(value)):
        return round(value.value)
    return 0
windows = cg.CGWindowListCopyWindowInfo(16 | 1, 0)
for i in range(cf.CFArrayGetCount(windows)):
    window = cf.CFArrayGetValueAtIndex(windows, i)
    owner = text(cf.CFDictionaryGetValue(window, key('kCGWindowOwnerName')))
    title = text(cf.CFDictionaryGetValue(window, key('kCGWindowName')))
    if 'parkir' in (owner + title).lower():
        bounds = cf.CFDictionaryGetValue(window, key('kCGWindowBounds'))
        ident = cf.CFNumberGetValue(cf.CFDictionaryGetValue(window, key('kCGWindowNumber')), 9, ctypes.byref(ctypes.c_int()))
        print('id', ident, owner, '|', title, '|', *[number(cf.CFDictionaryGetValue(bounds, key(k))) for k in ('X', 'Y', 'Width', 'Height')])
