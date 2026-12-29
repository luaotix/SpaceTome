"""Use a dedicated clipboard for the native RichEdit table round trip."""
from pathlib import Path
import subprocess
import sys
from pairs_station import editions, isolated, begin

if __name__ == '__main__':
    if len(sys.argv)==1:
        isolated(__file__,'grid')
    else:
        work=begin('grid')
        exe=Path(sys.argv[2]).resolve(strict=True)
        if editions.TARGET not in exe.parents or not exe.name.startswith('SpaceNotes-'):
            raise RuntimeError('Unexpected test runner')
        subprocess.run([exe,'--ignored','--nocapture','--exact','grid::tests::private'],
                       cwd=work,stdout=sys.stdout,stderr=sys.stderr,timeout=30,check=True)
