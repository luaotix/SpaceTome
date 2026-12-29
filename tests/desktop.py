"""Shared Win32 helpers for non-interactive desktop integration tests."""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import uuid
from pairs_station import editions, _api, _check, _launch, ROOT, ARTIFACTS, begin
from space_notes_desktop import Child

u = c.WinDLL("user32", use_last_error=True)
post = _api(u, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
send = _api(u, "SendMessageW", w.LPARAM, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
find = _api(u, "FindWindowW", w.HWND, w.LPCWSTR, w.LPCWSTR)
child = _api(u, "FindWindowExW", w.HWND, w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR)
get_pid = _api(u, "GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
get_style = _api(u, "GetWindowLongW", w.LONG, w.HWND, c.c_int)
get_rect = _api(u, "GetClientRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
get_child = _api(u, "GetDlgItem", w.HWND, w.HWND, c.c_int)
visible = lambda h: h and get_style(h, -16) & 0x10000000

def text(h):
    buf=c.create_unicode_buffer(5000)
    send(h,13,len(buf),c.addressof(buf))
    return buf.value.replace('\r\n','\n').replace('\r','\n')

def edit_font(h):
    """Inspect the selected LOGFONTW of an EDIT in this private window station."""
    data = c.create_string_buffer(92)
    get_object = _api(c.WinDLL("gdi32"), "GetObjectW", c.c_int, w.HANDLE, c.c_int, c.c_void_p)
    handle = send(h, 0x31, 0, 0)
    assert handle and get_object(handle, len(data), data) == len(data), handle
    face = data.raw[28:].decode("utf-16-le").split("\0")[0]
    height = -int.from_bytes(data.raw[:4], "little", signed=True)
    weight = int.from_bytes(data.raw[16:20], "little", signed=True)
    return face, height, weight

def rename_layout(hwnd, mode):
    prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)
    assert prop(hwnd, "SpaceLayout.Window.Mode") == mode
    title = "布局标题已修改 · 独立测试"
    buf = c.create_unicode_buffer(title)
    assert send(hwnd, 0x000C, 0, c.addressof(buf))
    assert text(hwnd) == title
