import sys, ctypes, time
x, y = int(sys.argv[1]), int(sys.argv[2])
cg = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
cf = ctypes.cdll.LoadLibrary('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32]
cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
class Point(ctypes.Structure):
    _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]
def event(kind):
    p = Point(x, y)
    return cg.CGEventCreateMouseEvent(None, kind, ctypes.byref(p), 0)
cg.CGEventPost(0, event(5)); time.sleep(0.15); cg.CGEventPost(0, event(1)); time.sleep(0.05); cg.CGEventPost(0, event(6))
