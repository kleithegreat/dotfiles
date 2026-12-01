import QtQuick
import qs

// Velocity survives a retarget, so geometry that changes mid-flight never stalls.
SpringAnimation {
    spring: Motion.stiffness
    damping: Motion.damping
    epsilon: 0.25
}
