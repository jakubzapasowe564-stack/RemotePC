"""Read the hardware inventory exposed to the desktop user."""
import functools
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import time

SYS = Path('/sys')
PROC = Path('/proc')
NA = 'Brak danych z systemu'


def read(path):
    try:
        value = path.read_text(errors='replace').strip()
        if value.casefold() not in ('none','unknown','default string','to be filled by o.e.m.','not specified'):
            return value
    except OSError:
        pass
    return ''


def command(*args):
    try:
        return subprocess.check_output(args,stderr=subprocess.DEVNULL,text=True,errors='replace',timeout=2,
                                       env={**os.environ,'LC_ALL':'C'})
    except (OSError,subprocess.SubprocessError):
        return ''


def disk_rows():
    try:
        disks=json.loads(command('lsblk','-bdJ','-o','NAME,MODEL,SIZE,TRAN,TYPE'))['blockdevices']
    except (ValueError,KeyError):
        return []
    return [(int(disk.get('size') or 0), (disk.get('model') or NA).strip())
            for disk in disks[:40] if disk.get('type')=='disk' and not re.match(r'^(zram|ram|loop)\d+$',disk['name'])]


def model_name(value):
    return re.sub(r' \[([0-9a-f]{4}:)?[0-9a-f]{4}\]$', '', value, flags=re.I).strip()


def short_cpu(model):
    name=re.sub(r'\s+\d+-Core Processor$|\s+Processor$','',model,flags=re.I)
    name=re.sub(r'\((?:R|TM)\)','',name,flags=re.I)
    return re.sub(r'^AMD (?=Ryzen|EPYC|Athlon)','',name,flags=re.I)


def short_gpu(vendor, chip):
    marketing=re.search(r'\[([^\[\]]+)\]',chip)
    name=marketing[1] if marketing else chip
    if 'NVIDIA' in vendor.upper():
        core=re.sub(r'^GeForce ','',name,flags=re.I)
        return 'NVIDIA '+core
    if 'Advanced Micro Devices' in vendor or vendor.startswith('AMD'):
        return 'AMD '+name
    return ('Intel '+name) if vendor.startswith('Intel') and not name.startswith('Intel') else name


def nvidia_memory():
    sizes={}
    for line in command('nvidia-smi','--query-gpu=pci.bus_id,memory.total','--format=csv,noheader,nounits').splitlines():
        slot,comma,size=line.partition(',')
        match=re.fullmatch(r'([0-9a-f]+):([0-9a-f]{2}:[0-9a-f]{2}\.[0-7])',slot.strip(),re.I)
        if comma and match and size.strip().isdigit():
            sizes[f'{int(match[1],16):04x}:{match[2].lower()}']=int(size.strip())*2**20
    return sizes


def gpus():
    rows=[]
    for block in command('lspci','-Dnnvmm').split('\n\n'):
        fields=dict(line.split(':\t',1) for line in block.splitlines() if ':\t' in line)
        if re.search(r'\[(?:0300|0302|0380)\]$',fields.get('Class','')) and fields.get('Device'):
            rows.append(fields)
    nvram=nvidia_memory() if any('NVIDIA' in f.get('Vendor','').upper() for f in rows) else {}
    result=[]
    for fields in rows[:12]:
        slot=fields['Slot']
        vendor=model_name(fields.get('Vendor',''))
        simple=short_gpu(vendor,model_name(fields['Device']))
        partner=model_name(fields.get('SVendor',''))
        board=model_name(fields.get('SDevice',''))
        generic=not board or re.fullmatch(r'(?:Device|Subsystem|Unknown)(?: [0-9a-f]+)?',board,re.I)
        # A subsystem vendor identifies the manufacturer. A subsystem model is only used when named.
        same_vendor=partner and ('NVIDIA' in partner.upper() and 'NVIDIA' in vendor.upper()
                                or 'Micro Devices' in partner and 'Micro Devices' in vendor or partner==vendor)
        badge='' if same_vendor or re.match(r'^Device(?: [0-9a-f]+)?$',partner,re.I) else partner
        if 'ASUSTeK' in badge:
            badge='ASUS'
        if badge and not generic:
            detailed=board if badge.lower() in board.lower() else badge+' '+board
            gpu_id=re.search(r'(?:GTX|RTX|RX|Arc)\s*[A-Z]?\d+(?:\s*Ti)?',simple,re.I)
            if gpu_id and re.sub(r'\s+','',gpu_id[0]).lower() not in re.sub(r'\s+','',detailed).lower():
                detailed+=' · '+simple
        else:
            detailed=(badge+' ' if badge else '')+simple
        if generic:
            subsystem=re.findall(r'\[([0-9a-f]{4})\]',fields.get('SVendor','')+' '+fields.get('SDevice',''),re.I)
            if len(subsystem)==2:
                detailed+=' · podsystem '+':'.join(subsystem)
        raw_memory=read(SYS/'bus/pci/devices'/slot/'mem_info_vram_total')
        vram=nvram.get(slot.lower(),0) or (int(raw_memory) if raw_memory.isdigit() else 0)
        # 10de:2182 is the desktop GTX 1660 Ti. NVIDIA specifies 6 GB GDDR6.
        # https://www.nvidia.com/pl-pl/geforce/graphics-cards/compare/
        if not vram and vendor.startswith('NVIDIA') and fields['Device'].lower().endswith('[2182]'):
            detailed+=' · 6 GB GDDR6 (spec. NVIDIA)'
        if vram:
            detailed+=f' · {vram/2**30:.1f}'.removesuffix('.0')+' GB VRAM'
        result.append((simple[:140],detailed[:280]))
    if not result:
        for card in sorted((SYS/'class/drm').glob('card[0-9]*')):
            vendor=read(card/'device/vendor')
            device=read(card/'device/device')
            if vendor and device:
                identifier=f'PCI {vendor}:{device}'
                result.append((identifier,identifier))
    return result[:12]


def ram_capacity(gib):
    sizes=(1,2,3,4,6,8,12,16,20,24,28,32,36,40,48,56,64,72,80,96,112,128,160,192,224,256,320,384,512,768,1024,1536,2048)
    for size in sizes:
        if gib<=size and size-gib<=max(.65,size*.075):
            return f'{size} GB'
    return f'{gib:.2f} GiB'


def ram_models():
    data=command('dmidecode','--type','17') if os.access('/dev/mem',os.R_OK) or os.access('/sys/firmware/dmi/tables/DMI',os.R_OK) else ''
    return parse_ram(data) or [('Moduły RAM','Numery części niedostępne dla bieżącego użytkownika')]


def parse_ram(data):
    result=[]
    for part in data.split('Memory Device')[1:]:
        fields=dict(re.findall(r'^ *[\t ]*([^:\n]+):[^\S\n]*([^\n]*)$',part,re.M))
        fields={key.strip():value.strip() for key,value in fields.items()}
        size=fields.get('Size','')
        model=fields.get('Part Number','')
        if size and 'No Module' not in size and model and model.casefold() not in ('unknown','not specified'):
            result.append((fields.get('Locator','RAM'), ' · '.join(v for v in (fields.get('Manufacturer'),model,size,fields.get('Configured Memory Speed') or fields.get('Speed')) if v)))
    return result


@functools.lru_cache(maxsize=1)
def _inventory(_five_minute_slot):
    system={}
    for line in read(Path('/etc/os-release')).splitlines():
        k, sep, v=line.partition('=')
        if sep:
            system[k]=v.strip('"')
    cpu=read(PROC/'cpuinfo')
    model=re.search(r'^model name\s*:\s*(.+)$',cpu,re.M)
    memory=re.search(r'^MemTotal:\s*(\d+)',read(PROC/'meminfo'),re.M)
    full_cpu=model[1].strip() if model else NA
    memory_gib=int(memory[1])*1024/2**30 if memory else None
    ram=ram_capacity(memory_gib) if memory_gib is not None else NA
    ram_details=f'{ram} · {memory_gib:.2f} GiB dostępne' if memory_gib is not None and ram.endswith(' GB') else ram
    graphics=gpus()
    disks=disk_rows()
    sizes=[f'{size/1e9:g} GB' for size,_ in disks]
    system_name=system.get('NAME',platform.system())
    detailed_system=system.get('PRETTY_NAME',system_name)+' · '+platform.machine()
    values=(short_cpu(full_cpu),'\n'.join(short for short,_ in graphics) or NA,ram,' + '.join(sizes) or NA,system_name)
    names=('Procesor','Karta graficzna','RAM','Dysk','System')
    details=(full_cpu,'\n'.join(full for _,full in graphics) or NA,ram_details,
             '\n'.join(f'{name} · {size}' for (_,name),size in zip(disks,sizes)) or NA,detailed_system)
    return dict(normal=list(zip(names,values)),models=list(zip(names,details)))


def device_info(ram_file):
    info=_inventory(int(time.monotonic())//300)
    try:
        modules=json.loads(read(ram_file) or '[]') or ram_models()
    except ValueError:
        modules=ram_models()
    details=info['models'].copy()
    total=details[2][1]
    details[2]=('RAM',total+'\n'+'\n'.join(f'{name}: {model}' for name,model in modules[:24]))
    return dict(normal=info['normal'],models=details)
