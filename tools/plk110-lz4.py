#!/usr/bin/env python3
"""Keep each compressed legacy frame block below the recovery reader's limit."""
import os
import subprocess
import sys

magic = bytes.fromhex('02214c18')
out = sys.stdout.buffer
out.write(magic)
while chunk := sys.stdin.buffer.read(4194304):
    block = subprocess.check_output([os.environ['PLK_LZ4'], *sys.argv[1:]], input=chunk)
    if block[:4] != magic or int.from_bytes(block[4:8], 'little') != len(block) - 8:
        raise ValueError('expected one legacy LZ4 block')
    out.write(block[4:])
