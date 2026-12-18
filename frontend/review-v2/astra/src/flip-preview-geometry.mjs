// Coordinates refer to the actual rendered bitmap, never the surrounding bars.
export function previewPoint(rect,x,y,w,h){
 const {left,top,width,height}=rect||{};
 if(![left,top,width,height,x,y].every(Number.isFinite)||width<=0||height<=0||
    !Number.isSafeInteger(w)||!Number.isSafeInteger(h)||w<=0||h<=0)return null;
 const px=(x-left)/width,py=(y-top)/height;
 return px>=0&&px<1&&py>=0&&py<1 ? [Math.min(w-1,Math.floor(px*w)),Math.min(h-1,Math.floor(py*h))] : null;
}
export function matchingRaster(iw,ih,w,h){
 return [iw,ih,w,h].every(n=>Number.isSafeInteger(n)&&n>0)&&iw*h===ih*w;
}