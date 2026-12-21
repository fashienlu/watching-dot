import React from 'react';
import {AccessibilityInfo,Animated,BackHandler,Easing,PanResponder,Pressable,ScrollView,StyleSheet,Text,View} from 'react-native';

type Props = {dark:boolean; setup:boolean; select:(settings:boolean)=>void; children?:React.ReactNode; dock?:React.ReactNode; refresh?:React.ReactNode; measure?:(height:number)=>void};

export function Navigation({dark,setup,select,children,dock,measure,refresh}:Props){
  const [open,setOpen]=React.useState(false);
  const [mounted,setMounted]=React.useState(false);
  const [reduce,setReduce]=React.useState(true);
  const slide=React.useRef(new Animated.Value(0)).current;
  React.useEffect(()=>{
    let live=true;
    const sub=AccessibilityInfo.addEventListener('reduceMotionChanged',setReduce);
    AccessibilityInfo.isReduceMotionEnabled()?.then(v=>{if(live)setReduce(v)}).catch(()=>{});
    return ()=>{live=false;sub.remove()};
  },[]);
  React.useEffect(()=>{
    if(!open&&!setup)return;
    const sub=BackHandler.addEventListener('hardwareBackPress',()=>{
      if(open)setOpen(false);else select(false);
      return true;
    });
    return ()=>sub.remove();
  },[open,setup,select]);
  React.useEffect(()=>{
    if(!open&&!mounted)return;
    if(reduce){slide.setValue(Number(open));setMounted(open);return}
    const motion=Animated.timing(slide,{toValue:Number(open),duration:open?225:175,easing:Easing.out(Easing.cubic),useNativeDriver:true});
    motion.start(({finished})=>{if(finished&&!open)setMounted(false)});
    return ()=>motion.stop();
  },[open,mounted,reduce,slide]);
  const pan=React.useMemo(()=>PanResponder.create({
    onMoveShouldSetPanResponder:(_,g)=>g.dx < -14 && Math.abs(g.dx)>2*Math.abs(g.dy),
    onPanResponderRelease:(_,g)=>{if(g.dx < -54||g.vx < -0.55)setOpen(false)},
  }),[]);
  const ink=dark?'#f3f7ff':'#152338',blue=dark?'#a5caff':'#115dc6';
  const surface={backgroundColor:dark?'rgba(35,46,64,.97)':'rgba(255,255,255,.96)',borderColor:dark?'#495a72':'#d7e3f2'};
  const item=(label:string,action:()=>void,current=false,drawer=false)=>(
    <Pressable accessibilityRole="button" accessibilityState={{selected:current}} onPress={action}
      style={({pressed})=>[s.item,drawer&&s.line,{backgroundColor:pressed||current?(dark?'#304c73':'#e2efff'):'transparent'}]}>
      <Text style={{color:current?blue:ink,fontWeight:current?'700':'500',fontSize:15}}>{label}</Text>
    </Pressable>);
  return <>
    <View style={measure?s.page:undefined} importantForAccessibility={mounted?'no-hide-descendants':'auto'}>
      {children}
      <View pointerEvents="box-none" style={measure?s.dock:undefined} onLayout={e=>measure?.(e.nativeEvent.layout.height)}>
        {dock}{!setup&&refresh}
        <View style={[s.tabs,surface]}>
          {item('菜单',()=>{setMounted(true);setOpen(true)})}
          {item(setup?'返回聊天':'聊天',()=>select(false),!setup)}
          {item('设置',()=>select(true),setup)}
        </View>
      </View>
    </View>
    {mounted&&<View accessibilityViewIsModal style={StyleSheet.absoluteFill}>
      <Animated.View style={[StyleSheet.absoluteFill,{backgroundColor:'#07132766',opacity:slide}]}>
        <Pressable accessibilityLabel="关闭菜单" style={StyleSheet.absoluteFill} onPress={()=>setOpen(false)}/>
      </Animated.View>
      <Animated.View {...pan.panHandlers} style={[s.drawer,surface,{transform:[{translateX:slide.interpolate({inputRange:[0,1],outputRange:[-320,0]})}]}]}>
        <ScrollView contentContainerStyle={s.inside}>
          <Text accessibilityRole="header" style={[s.brand,{color:ink}]}>Watching Dot</Text>
          {item('与 Big 的对话',()=>{setOpen(false);select(false)},!setup,true)}
          {item('设置',()=>{setOpen(false);select(true)},setup,true)}
          {item('关闭',()=>setOpen(false),false,true)}
        </ScrollView>
      </Animated.View>
    </View>}
  </>;
}

const s=StyleSheet.create({
  page:{flex:1},
  dock:{position:'absolute',bottom:0,left:0,right:0,paddingHorizontal:12,paddingBottom:10,gap:8},
  tabs:{flexDirection:'row',alignSelf:'center',alignItems:'center',borderRadius:36,borderWidth:1,padding:4,elevation:6,maxWidth:'100%'},
  item:{minHeight:48,minWidth:48,flexShrink:1,justifyContent:'center',alignItems:'center',borderRadius:26,paddingHorizontal:15},
  line:{alignItems:'flex-start',borderRadius:16},
  drawer:{height:'100%',width:'82%',maxWidth:312,borderWidth:1,borderTopRightRadius:30,borderBottomRightRadius:30,elevation:7},
  inside:{padding:18,gap:8},
  brand:{fontSize:25,fontWeight:'700',letterSpacing:-.7,marginVertical:24,marginHorizontal:10},
});
