import time
from datetime import datetime
from itertools import cycle

activities = [
    "小松鼠在长椅下捡到一颗松果。",
    "小松鼠把松果藏进了树洞。",
    "小松鼠趴在树枝上晒太阳。",
    "小松鼠跳下树，跑回了长椅旁。",
]

for activity in cycle(activities):
    print(datetime.now().strftime("%H:%M:%S"), "INFO ", activity)
    time.sleep(10)
