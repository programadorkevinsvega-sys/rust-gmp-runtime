//! Complete per-VMA inventory from Linux /proc/self/smaps.
use std::collections::BTreeMap;
use std::fs::{self,File};
use std::io::{BufWriter,Write};
use std::path::Path;

#[derive(Clone,Debug,Default)]
struct Mapping {
 range:String, permissions:String, offset:String, device:String, inode:String, pathname:String,
 size:u64,rss:u64,pss:u64,pss_anon:u64,pss_file:u64,pss_shmem:u64,anonymous:u64,
 private_clean:u64,private_dirty:u64,shared_clean:u64,shared_dirty:u64,swap:u64,
}
impl Mapping {
 fn category(&self)->&'static str {
  match self.pathname.as_str() {
   "[heap]"=>"libc_heap_or_allocator_heap",
   name if name.starts_with("[stack")=>"native_thread_stack",
   name if name.starts_with('[')=>"kernel_special",
   name if name.starts_with('/')=>"file_backed_library_or_file",
   _=>"anonymous_unclassified_stack_allocator_or_runtime",
  }
 }
}
fn read_smaps()->Result<Vec<Mapping>,std::io::Error>{
 let source=fs::read_to_string("/proc/self/smaps")?; let mut out=Vec::new(); let mut current:Option<Mapping>=None;
 for line in source.lines(){
  let mut fields=line.split_whitespace(); let first=fields.next().unwrap_or_default();
  let header=first.split_once('-').is_some_and(|(a,b)|u64::from_str_radix(a,16).is_ok()&&u64::from_str_radix(b,16).is_ok());
  if header {
   if let Some(m)=current.take(){out.push(m);}
   let rest:Vec<_>=fields.collect();
   current=Some(Mapping{range:first.into(),permissions:rest.first().unwrap_or(&"").to_string(),offset:rest.get(1).unwrap_or(&"").to_string(),device:rest.get(2).unwrap_or(&"").to_string(),inode:rest.get(3).unwrap_or(&"").to_string(),pathname:rest.get(4..).unwrap_or_default().join(" "),..Mapping::default()});
   continue;
  }
  let Some(m)=current.as_mut() else {continue}; let Some((key,raw))=line.split_once(':') else {continue};
  let value=raw.split_whitespace().next().and_then(|v|v.parse::<u64>().ok()).unwrap_or(0);
  match key {"Size"=>m.size=value,"Rss"=>m.rss=value,"Pss"=>m.pss=value,"Pss_Anon"=>m.pss_anon=value,"Pss_File"=>m.pss_file=value,"Pss_Shmem"=>m.pss_shmem=value,"Anonymous"=>m.anonymous=value,"Private_Clean"=>m.private_clean=value,"Private_Dirty"=>m.private_dirty=value,"Shared_Clean"=>m.shared_clean=value,"Shared_Dirty"=>m.shared_dirty=value,"Swap"=>m.swap=value,_=>{}}
 }
 if let Some(m)=current{out.push(m);} Ok(out)
}
/// Writes every VMA, including its exact address range, permissions, path and smaps accounting.
pub fn write_snapshot(path:impl AsRef<Path>,phase:&str)->Result<usize,Box<dyn std::error::Error>>{
 let mappings=read_smaps()?; let mut file=BufWriter::new(File::create(path)?);
 writeln!(file,"phase\tcategory\trange\tpermissions\toffset\tdevice\tinode\tpathname\tsize_kib\trss_kib\tpss_kib\tpss_anon_kib\tpss_file_kib\tpss_shmem_kib\tanonymous_kib\tprivate_clean_kib\tprivate_dirty_kib\tshared_clean_kib\tshared_dirty_kib\tswap_kib")?;
 for m in &mappings {writeln!(file,"{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",phase,m.category(),m.range,m.permissions,m.offset,m.device,m.inode,m.pathname.replace('\t'," "),m.size,m.rss,m.pss,m.pss_anon,m.pss_file,m.pss_shmem,m.anonymous,m.private_clean,m.private_dirty,m.shared_clean,m.shared_dirty,m.swap)?;}
 file.flush()?; Ok(mappings.len())
}
fn read_snapshot(path:impl AsRef<Path>)->Result<BTreeMap<String,Mapping>,Box<dyn std::error::Error>>{
 let source=fs::read_to_string(path)?; let mut out=BTreeMap::new();
 for line in source.lines().skip(1){let f:Vec<_>=line.split('\t').collect();if f.len()!=20{continue;}let n=|i:usize|f[i].parse::<u64>().unwrap_or(0);
 let m=Mapping{range:f[2].into(),permissions:f[3].into(),offset:f[4].into(),device:f[5].into(),inode:f[6].into(),pathname:f[7].into(),size:n(8),rss:n(9),pss:n(10),pss_anon:n(11),pss_file:n(12),pss_shmem:n(13),anonymous:n(14),private_clean:n(15),private_dirty:n(16),shared_clean:n(17),shared_dirty:n(18),swap:n(19)};
 out.insert(m.range.clone(),m);}
 Ok(out)
}
/// Compares two saved inventories and attributes new, removed and resized VMAs.
pub fn compare(before:impl AsRef<Path>,after:impl AsRef<Path>)->Result<String,Box<dyn std::error::Error>>{
 let a=read_snapshot(before)?;let b=read_snapshot(after)?;
 let added:Vec<_>=b.keys().filter(|k|!a.contains_key(*k)).cloned().collect();
 let removed:Vec<_>=a.keys().filter(|k|!b.contains_key(*k)).cloned().collect();
 let changed:Vec<_>=a.iter().filter_map(|(k,x)|b.get(k).filter(|y|x.size!=y.size||x.rss!=y.rss||x.pss!=y.pss).map(|y|(k.clone(),y.size as i128-x.size as i128,y.rss as i128-x.rss as i128,y.pss as i128-x.pss as i128))).collect();
 let sum=|items:Vec<&Mapping>,field:fn(&Mapping)->u64|items.into_iter().map(field).sum::<u64>();
 let before_size=sum(a.values().collect(),|m|m.size);let after_size=sum(b.values().collect(),|m|m.size);
 let before_rss=sum(a.values().collect(),|m|m.rss);let after_rss=sum(b.values().collect(),|m|m.rss);
 let before_pss=sum(a.values().collect(),|m|m.pss);let after_pss=sum(b.values().collect(),|m|m.pss);
 let mut categories=BTreeMap::<&str,(usize,u64,u64,u64)>::new();
 for m in b.values(){let e=categories.entry(m.category()).or_default();e.0+=1;e.1+=m.size;e.2+=m.rss;e.3+=m.pss;}
 Ok(format!("vma_attribution before_count={} after_count={} added_count={} removed_count={} changed_count={} size_delta_kib={} rss_delta_kib={} pss_delta_kib={} added_ranges={:?} removed_ranges={:?} resized_ranges={:?} after_categories={:?}",a.len(),b.len(),added.len(),removed.len(),changed.len(),after_size as i128-before_size as i128,after_rss as i128-before_rss as i128,after_pss as i128-before_pss as i128,added,removed,changed,categories))
}
