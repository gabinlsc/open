//! La mémoire des images décodées.
//!
//! FFmpeg garde pour lui les images qu'on lui rend, autant qu'il y en a eu en même temps, tant que le fichier reste
//! ouvert. Un cache de 1,5 Go s'y retrouvait donc une fois par fichier. Ici, tous les décodeurs puisent dans la même
//! réserve, et le surplus retourne à Windows.

use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::Mutex;

use ffmpeg_sys_next as sys;

use crate::ff::{ENOMEM, RawFrame, check};
use crate::{MediaError, Result};

/// Ce qu'on garde sous la main : deux secondes de haute définition, une demi-seconde de 4K.
const KEEP: usize = 192 << 20;
/// Le plus grand alignement demandé par les décodeurs, comme dans FFmpeg.
const ALIGN: usize = 64;

struct Block(*mut u8, usize);
// SAFETY: un bloc libre n'appartient à personne d'autre que la réserve.
unsafe impl Send for Block {}

static FREE: Mutex<Vec<Block>> = Mutex::new(Vec::new());

unsafe extern "C" fn give(size: *mut c_void, data: *mut u8) {
    let size = size as usize;
    let mut free = FREE.lock().unwrap_or_else(|e| e.into_inner());
    free.push(Block(data, size));
    let mut held: usize = free.iter().map(|b| b.1).sum();
    while held > KEEP {
        // Les plus anciens d'abord : ils sont d'une taille dont on ne se sert peut-être plus.
        let old = free.remove(0);
        held -= old.1;
        // SAFETY: le bloc vient de `av_mallocz`, et il n'est plus dans la réserve.
        unsafe { sys::av_free(old.0.cast()) };
    }
}

unsafe fn take(size: usize) -> *mut sys::AVBufferRef {
    let known = {
        let mut free = FREE.lock().unwrap_or_else(|e| e.into_inner());
        free.iter().rposition(|b| b.1 == size).map(|i| free.remove(i).0)
    };
    unsafe {
        let data = known.unwrap_or_else(|| sys::av_mallocz(size).cast());
        if data.is_null() {
            return ptr::null_mut();
        }
        let buf = sys::av_buffer_create(data, size, Some(give), size as *mut c_void, 0);
        if buf.is_null() {
            sys::av_free(data.cast());
        }
        buf
    }
}

/// Donne ses plans à une image dont on connaît la taille et le format. Mêmes marges que FFmpeg.
unsafe fn fill(ctx: *mut sys::AVCodecContext, f: *mut sys::AVFrame) -> c_int {
    unsafe {
        let f = &mut *f;
        let format = std::mem::transmute::<c_int, sys::AVPixelFormat>(f.format);
        let (mut w, mut h) = (f.width, f.height);
        let mut align = [0 as c_int; 8];
        sys::avcodec_align_dimensions2(ctx, &mut w, &mut h, align.as_mut_ptr());
        let mut line = [0 as c_int; 4];
        loop {
            let code = sys::av_image_fill_linesizes(line.as_mut_ptr(), format, w);
            if code < 0 {
                return code;
            }
            if line.iter().zip(align).all(|(l, a)| l % a.max(1) == 0) {
                break;
            }
            w += w & !(w - 1);
        }
        let mut size = [0usize; 4];
        let code = sys::av_image_fill_plane_sizes(size.as_mut_ptr(), format, h, line.map(|l| l as isize).as_ptr());
        if code < 0 {
            return code;
        }
        for (i, (&size, &line)) in size.iter().zip(&line).enumerate() {
            if size == 0 {
                break;
            }
            let buf = take(size + 16 + ALIGN - 1);
            if buf.is_null() {
                sys::av_frame_unref(f);
                return ENOMEM;
            }
            (f.buf[i], f.data[i], f.linesize[i]) = (buf, (*buf).data, line);
        }
        f.extended_data = f.data.as_mut_ptr();
        0
    }
}

/// À brancher sur `get_buffer2`. Les images qui restent sur la carte graphique gardent le chemin de FFmpeg.
pub(crate) unsafe extern "C" fn buffer(ctx: *mut sys::AVCodecContext, f: *mut sys::AVFrame, flags: c_int) -> c_int {
    unsafe {
        if !(*ctx).hw_frames_ctx.is_null() || !(*f).hw_frames_ctx.is_null() || !direct((*ctx).codec) {
            return sys::avcodec_default_get_buffer2(ctx, f, flags);
        }
        fill(ctx, f)
    }
}

/// Ce décodeur accepte-t-il la mémoire qu'on lui donne ?
pub(crate) unsafe fn direct(codec: *const sys::AVCodec) -> bool {
    unsafe { !codec.is_null() && (*codec).capabilities & (sys::AV_CODEC_CAP_DR1 as c_int) != 0 }
}

/// L'image d'un décodeur qui n'en accepte pas, recopiée chez nous.
pub(crate) unsafe fn own(ctx: *mut sys::AVCodecContext, raw: RawFrame) -> Result<RawFrame> {
    unsafe {
        let out = RawFrame::new()?;
        ((*out.0).width, (*out.0).height, (*out.0).format) = ((*raw.0).width, (*raw.0).height, (*raw.0).format);
        if fill(ctx, out.0) < 0 {
            return Err(MediaError::Memory);
        }
        check(sys::av_frame_copy(out.0, raw.0))?;
        check(sys::av_frame_copy_props(out.0, raw.0))?;
        Ok(out)
    }
}

/// Octets libres gardés en réserve.
#[cfg(test)]
fn spare() -> usize {
    FREE.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|b| b.1).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_back_is_reused_then_given_up() {
        unsafe {
            let size = 40 << 20;
            let mut all: Vec<_> = (0..8).map(|_| take(size)).collect();
            assert!(all.iter().all(|b| !b.is_null()));
            all.iter_mut().for_each(|b| sys::av_buffer_unref(b));
            assert!(spare() <= KEEP && spare() >= size);
            let mut again = take(size);
            assert!(spare() <= KEEP - size);
            sys::av_buffer_unref(&mut again);
        }
    }
}
